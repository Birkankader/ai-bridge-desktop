//! `${VAR}` placeholder expansion for MCP server configs.
//!
//! Ports `backend/src/core/features/mcp-env-expansion.ts` and its tests. A `.mcp.json` is meant to
//! be committed and shared by a team, so its secrets and machine-specific paths are written as
//! placeholders that each machine fills in. The `claude` CLI expands them before it spawns a
//! server; anything that spawns a server itself has to do the same, or the server receives the
//! literal `${VAR}` text as its configuration (#364).
//!
//! The grammar mirrors what the CLI accepts, so a config that works in the terminal works here
//! too (every expectation in the tests was measured against the CLI):
//!
//! ```text
//! ${VAR}            -> the value of VAR, when resolvable
//! ${VAR:-fallback}  -> VAR when resolvable, otherwise `fallback`
//! pre-${VAR}-post   -> expanded in place, the surrounding text is kept
//! ${MISSING}        -> left verbatim, and the name is reported as missing
//! ```
//!
//! Leaving an unresolvable placeholder verbatim (rather than substituting an empty string) is
//! deliberate: an empty value looks like a configured-but-blank setting, while the untouched
//! `${VAR}` text keeps the misconfiguration visible. Callers get the names back so they can
//! surface them instead of failing mutely.

use super::types::JsonObject;
use crate::cli::Env;
use regex::{Captures, Regex};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Where a placeholder's value may come from. A parameter and not the process environment, so the
/// resolution order is decided by the caller (and is testable without touching the process).
pub trait EnvSource {
    fn lookup(&self, name: &str) -> Option<&str>;
}

impl EnvSource for Env {
    fn lookup(&self, name: &str) -> Option<&str> {
        self.get(name)
    }
}

impl EnvSource for HashMap<String, String> {
    fn lookup(&self, name: &str) -> Option<&str> {
        self.get(name).map(String::as_str)
    }
}

/// Matches `${NAME}` and `${NAME:-fallback}`.
///
/// `NAME` follows the POSIX shell rule (leading letter or underscore, then alphanumerics and
/// underscores), which is also what the CLI accepts. The fallback may hold anything up to the
/// closing brace, so `${VAR:-}` is a valid way to spell "empty when unset".
fn placeholder() -> &'static Regex {
    static PLACEHOLDER: OnceLock<Regex> = OnceLock::new();
    PLACEHOLDER.get_or_init(|| {
        Regex::new(r"\$\{([A-Za-z_][A-Za-z0-9_]*)(?::-([^}]*))?\}").expect("a valid pattern")
    })
}

/// Outcome of expanding one string: the result plus any names that could not be resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expansion {
    pub expanded: String,
    /// Names of placeholders with no value and no fallback, in first-seen order, deduplicated.
    pub missing_vars: Vec<String>,
}

/// Expand every placeholder in `value` against `source`.
///
/// A variable that is present but empty counts as resolved (an explicit empty value is a choice
/// the user made, not a missing one), so `${VAR:-fallback}` yields the empty string rather than
/// the fallback in that case: shell `:-` semantics only for UNSET variables.
///
/// A resolved value is never expanded again: a value that itself looks like a placeholder is left
/// alone, otherwise a config value could reach a variable the user never referenced.
pub fn expand_placeholders(value: &str, source: &dyn EnvSource) -> Expansion {
    let mut missing: Vec<String> = Vec::new();
    let expanded = placeholder().replace_all(value, |caps: &Captures| {
        let name = &caps[1];
        if let Some(resolved) = source.lookup(name) {
            return resolved.to_owned();
        }
        if let Some(fallback) = caps.get(2) {
            return fallback.as_str().to_owned();
        }
        if !missing.iter().any(|seen| seen == name) {
            missing.push(name.to_owned());
        }
        caps[0].to_owned()
    });
    Expansion {
        expanded: expanded.into_owned(),
        missing_vars: missing,
    }
}

/// True when `value` contains at least one placeholder. A cheap pre-check for callers.
pub fn has_placeholder(value: &str) -> bool {
    placeholder().is_match(value)
}

/// A server config with its placeholders resolved, plus what could not be resolved.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpandedServerConfig {
    pub config: JsonObject,
    /// Names of placeholders left unresolved anywhere in the config, deduplicated.
    pub missing_vars: Vec<String>,
}

/// Expand every placeholder-bearing field of a server config.
///
/// The fields covered are the ones the CLI expands: `command`, `args`, `env`, `url` and `headers`.
/// The transport-identifying fields (`type`, and the claude.ai connector's `id` / `displayName` /
/// `iconUrl`) are not user-authored templates and are passed through, and so is every key this
/// does not know.
///
/// The input is never mutated: expansion happens on a copy, so the caller keeps the verbatim
/// config it read from disk (original data preservation) and can still show the user what they
/// wrote. Only values are expanded, never keys: a variable name is chosen by the user and
/// resolving it would let a value silently rename the setting it is bound to.
pub fn expand_mcp_server_config(
    config: &JsonObject,
    source: &dyn EnvSource,
) -> ExpandedServerConfig {
    let mut missing: Vec<String> = Vec::new();
    let mut expand = |value: &Value| -> Value {
        let Value::String(text) = value else {
            // Not text (a hand-edited config): nothing to expand, and nothing to invent.
            return value.clone();
        };
        let expansion = expand_placeholders(text, source);
        for name in expansion.missing_vars {
            if !missing.contains(&name) {
                missing.push(name);
            }
        }
        Value::String(expansion.expanded)
    };

    let mut expanded = config.clone();
    if let Some(command) = config.get("command") {
        expanded.insert("command".into(), expand(command));
    }
    if let Some(Value::Array(args)) = config.get("args") {
        expanded.insert(
            "args".into(),
            Value::Array(args.iter().map(&mut expand).collect()),
        );
    }
    if let Some(Value::Object(env)) = config.get("env") {
        let mapped: JsonObject = env.iter().map(|(k, v)| (k.clone(), expand(v))).collect();
        expanded.insert("env".into(), Value::Object(mapped));
    }
    if let Some(url) = config.get("url") {
        expanded.insert("url".into(), expand(url));
    }
    if let Some(Value::Object(headers)) = config.get("headers") {
        let mapped: JsonObject = headers
            .iter()
            .map(|(k, v)| (k.clone(), expand(v)))
            .collect();
        expanded.insert("headers".into(), Value::Object(mapped));
    }
    ExpandedServerConfig {
        config: expanded,
        missing_vars: missing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Every expectation below was measured against the `claude` CLI (2.1.170 and 2.1.251) by
    // pointing a stdio MCP server at a probe that records the env it was spawned with. They are
    // the contract this module has to keep, not guesses about the grammar.
    fn source() -> HashMap<String, String> {
        [("SET", "resolved-value"), ("EMPTY", "")]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect()
    }

    fn config(value: Value) -> JsonObject {
        value.as_object().cloned().expect("an object")
    }

    #[test]
    fn expands_placeholders_as_the_cli_does() {
        struct Case {
            name: &'static str,
            input: &'static str,
            expanded: &'static str,
            missing: &'static [&'static str],
        }
        let cases = [
            Case {
                name: "substitutes a resolvable placeholder",
                input: "${SET}",
                expanded: "resolved-value",
                missing: &[],
            },
            Case {
                name: "uses the fallback when the variable is unset",
                input: "${UNSET:-fallback-value}",
                expanded: "fallback-value",
                missing: &[],
            },
            Case {
                name: "prefers the variable over the fallback when it is set",
                input: "${SET:-fallback-value}",
                expanded: "resolved-value",
                missing: &[],
            },
            Case {
                name: "treats an empty variable as resolved, not as unset",
                input: "${EMPTY:-fallback-value}",
                expanded: "",
                missing: &[],
            },
            Case {
                name: "accepts an empty fallback",
                input: "${UNSET:-}",
                expanded: "",
                missing: &[],
            },
            Case {
                name: "leaves an unresolvable placeholder verbatim and reports it",
                input: "${UNSET}",
                expanded: "${UNSET}",
                missing: &["UNSET"],
            },
            Case {
                name: "expands in place, keeping surrounding text",
                input: "prefix-${SET}-suffix",
                expanded: "prefix-resolved-value-suffix",
                missing: &[],
            },
            Case {
                name: "expands several placeholders in one string",
                input: "${SET}/${UNSET:-fb}/${SET}",
                expanded: "resolved-value/fb/resolved-value",
                missing: &[],
            },
            Case {
                name: "reports each missing name once, in first-seen order",
                input: "${B_MISSING} ${A_MISSING} ${B_MISSING}",
                expanded: "${B_MISSING} ${A_MISSING} ${B_MISSING}",
                missing: &["B_MISSING", "A_MISSING"],
            },
            Case {
                name: "passes through a string with no placeholder",
                input: "postgresql://user:pass@host:5432/db",
                expanded: "postgresql://user:pass@host:5432/db",
                missing: &[],
            },
            Case {
                name: "ignores a bare $VAR without braces",
                input: "$SET",
                expanded: "$SET",
                missing: &[],
            },
            Case {
                name: "ignores a name that starts with a digit",
                input: "${1BAD}",
                expanded: "${1BAD}",
                missing: &[],
            },
            Case {
                name: "ignores an unclosed placeholder",
                input: "${SET",
                expanded: "${SET",
                missing: &[],
            },
        ];
        for case in cases {
            let got = expand_placeholders(case.input, &source());
            assert_eq!(got.expanded, case.expanded, "{}", case.name);
            assert_eq!(got.missing_vars, case.missing, "{}", case.name);
        }
    }

    #[test]
    fn does_not_treat_an_expanded_value_as_a_placeholder_to_expand_again() {
        // A resolved value that itself looks like a placeholder must be left alone, otherwise a
        // config value could reach a variable the user never referenced.
        let source: HashMap<String, String> = [("OUTER", "${INNER}"), ("INNER", "secret")]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        let got = expand_placeholders("${OUTER}", &source);
        assert_eq!(got.expanded, "${INNER}");
        assert!(got.missing_vars.is_empty());
    }

    #[test]
    fn detects_a_placeholder() {
        assert!(has_placeholder("${VAR}"));
        assert!(has_placeholder("pre-${VAR:-x}-post"));
    }

    #[test]
    fn rejects_strings_without_one() {
        assert!(!has_placeholder("plain"));
        assert!(!has_placeholder("$VAR"));
    }

    #[test]
    fn repeated_checks_stand_alone() {
        // A shared stateful /g regex would alternate true/false in JavaScript; each call must
        // stand alone.
        for _ in 0..3 {
            assert!(has_placeholder("${VAR}"));
        }
    }

    fn sample_source() -> HashMap<String, String> {
        [
            ("URI", "postgresql://user:pass@host:5432/db"),
            ("BIN", "/opt/bin/server"),
            ("TOKEN", "t0ken"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
    }

    #[test]
    fn expands_the_stdio_fields_command_args_and_env_values() {
        // The reproduction from #364: a docker-run server whose secret lives in a placeholder.
        // All three fields have to resolve, not just env.
        let expanded = expand_mcp_server_config(
            &config(json!({
                "type": "stdio",
                "command": "${BIN}",
                "args": ["run", "--uri=${URI}"],
                "env": { "DATABASE_URI": "${URI}" }
            })),
            &sample_source(),
        );
        assert_eq!(expanded.config["command"], "/opt/bin/server");
        assert_eq!(
            expanded.config["args"],
            json!(["run", "--uri=postgresql://user:pass@host:5432/db"])
        );
        assert_eq!(
            expanded.config["env"],
            json!({ "DATABASE_URI": "postgresql://user:pass@host:5432/db" })
        );
        assert!(expanded.missing_vars.is_empty());
    }

    #[test]
    fn expands_the_remote_fields_url_and_header_values() {
        let expanded = expand_mcp_server_config(
            &config(json!({
                "type": "http",
                "url": "https://api.example.com/${TOKEN}/mcp",
                "headers": { "Authorization": "Bearer ${TOKEN}" }
            })),
            &sample_source(),
        );
        assert_eq!(expanded.config["url"], "https://api.example.com/t0ken/mcp");
        assert_eq!(
            expanded.config["headers"],
            json!({ "Authorization": "Bearer t0ken" })
        );
    }

    #[test]
    fn expands_env_values_but_never_env_keys() {
        // Resolving a key would let a value rename the setting it is bound to.
        let expanded = expand_mcp_server_config(
            &config(json!({ "type": "stdio", "command": "x", "env": { "${URI}": "${URI}" } })),
            &sample_source(),
        );
        assert_eq!(
            expanded.config["env"],
            json!({ "${URI}": "postgresql://user:pass@host:5432/db" })
        );
    }

    #[test]
    fn collects_missing_names_across_every_field_deduplicated() {
        let expanded = expand_mcp_server_config(
            &config(json!({
                "type": "stdio",
                "command": "${NOPE}",
                "args": ["${NOPE}", "${ALSO_NOPE}"],
                "env": { "A": "${NOPE}" }
            })),
            &sample_source(),
        );
        assert_eq!(expanded.missing_vars, ["NOPE", "ALSO_NOPE"]);
    }

    #[test]
    fn leaves_the_input_config_untouched() {
        // The caller keeps the verbatim config it read from disk, so the UI can still show the
        // user what they actually wrote.
        let original = config(json!({
            "type": "stdio",
            "command": "${BIN}",
            "args": ["${URI}"],
            "env": { "DATABASE_URI": "${URI}" }
        }));
        let snapshot = original.clone();
        let _ = expand_mcp_server_config(&original, &sample_source());
        assert_eq!(original, snapshot);
    }

    #[test]
    fn passes_through_a_config_with_no_placeholders() {
        let original =
            config(json!({ "type": "stdio", "command": "npx", "args": ["-y", "some-server"] }));
        let expanded = expand_mcp_server_config(&original, &sample_source());
        assert_eq!(expanded.config, original);
        assert!(expanded.missing_vars.is_empty());
    }

    #[test]
    fn omits_fields_the_config_did_not_define() {
        let expanded = expand_mcp_server_config(
            &config(json!({ "type": "stdio", "command": "x" })),
            &sample_source(),
        );
        for key in ["args", "env", "url", "headers"] {
            assert!(!expanded.config.contains_key(key), "{key}");
        }
    }

    #[test]
    fn keeps_the_keys_it_does_not_know_and_the_order_of_all_keys() {
        let expanded = expand_mcp_server_config(
            &config(
                json!({ "id": "drive", "type": "claudeai-proxy", "url": "https://${TOKEN}.example", "displayName": "${TOKEN}" }),
            ),
            &sample_source(),
        );
        let keys: Vec<&str> = expanded.config.keys().map(String::as_str).collect();
        assert_eq!(keys, ["id", "type", "url", "displayName"]);
        // The connector's display name is not a template.
        assert_eq!(expanded.config["displayName"], "${TOKEN}");
        assert_eq!(expanded.config["url"], "https://t0ken.example");
    }

    #[test]
    fn the_process_environment_type_is_a_source_too() {
        let env = Env::new().with("SET", "from-env");
        assert_eq!(expand_placeholders("${SET}", &env).expanded, "from-env");
    }
}
