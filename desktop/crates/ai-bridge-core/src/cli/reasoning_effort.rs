//! The reasoning effort a chat is launched with.
//!
//! Ports `backend/src/core/features/reasoning-effort.ts`. AI Bridge preferences differ from
//! Claude's persisted schema: a launch can use `max`.

use super::env::Env;
use serde_json::{json, Map, Value};

pub const REASONING_EFFORTS: [&str; 6] = ["auto", "low", "medium", "high", "xhigh", "max"];

pub fn is_reasoning_effort(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|effort| REASONING_EFFORTS.contains(&effort))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReasoningLaunch {
    /// CLI flags: `--effort <level>`, or none for `auto`.
    pub args: Vec<String>,
    /// Environment variables the CLI is started with.
    pub env: Vec<(String, String)>,
    /// What decides whether a warm process can keep serving: a different fingerprint needs a new
    /// process. Only launch-affecting values are retained; provider credentials never enter it.
    pub fingerprint: String,
}

fn is_true(settings: &Map<String, Value>, key: &str) -> bool {
    settings.get(key) == Some(&Value::Bool(true))
}

/// The flags, variables and fingerprint for a saved preference (`reasoningEffort`) given the
/// provider's own settings (Claude's `settings.json` for the project) and the inherited
/// environment.
pub fn reasoning_launch(
    preference: &Value,
    provider_settings: &Map<String, Value>,
    inherited_env: &Env,
) -> ReasoningLaunch {
    let effort = if is_reasoning_effort(preference) {
        preference.as_str().unwrap_or("auto")
    } else {
        "auto"
    };
    if effort != "auto" {
        return ReasoningLaunch {
            args: vec!["--effort".into(), effort.into()],
            // Claude consults this inherited variable before its session flag. Keep both
            // consistent so a parent shell's effort cannot silently win.
            env: vec![("CLAUDE_CODE_EFFORT_LEVEL".into(), effort.into())],
            fingerprint: json!([
                effort,
                is_true(provider_settings, "ultracode"),
                is_true(provider_settings, "disableWorkflows")
            ])
            .to_string(),
        };
    }
    let provider_env_effort = provider_settings
        .get("env")
        .and_then(Value::as_object)
        .and_then(|env| env.get("CLAUDE_CODE_EFFORT_LEVEL"))
        .and_then(Value::as_str);
    ReasoningLaunch {
        args: Vec::new(),
        env: Vec::new(),
        // Auto delegates to the provider. Changes to its launch-time inputs need a new process
        // too: a warm CLI does not reload its active effort from disk.
        fingerprint: json!([
            "auto",
            provider_settings.get("effortLevel").and_then(Value::as_str),
            is_true(provider_settings, "ultracode"),
            is_true(provider_settings, "disableWorkflows"),
            provider_env_effort,
            inherited_env.get("CLAUDE_CODE_EFFORT_LEVEL"),
            inherited_env.get("CLAUDE_CONFIG_DIR"),
        ])
        .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn knows_the_six_preferences() {
        for effort in REASONING_EFFORTS {
            assert!(is_reasoning_effort(&json!(effort)));
        }
        assert!(!is_reasoning_effort(&json!("ultra")));
        assert!(!is_reasoning_effort(&json!(3)));
        assert!(!is_reasoning_effort(&Value::Null));
    }

    #[test]
    fn an_explicit_effort_sets_both_the_flag_and_the_variable() {
        let launch = reasoning_launch(&json!("high"), &Map::new(), &Env::new());
        assert_eq!(launch.args, vec!["--effort", "high"]);
        assert_eq!(
            launch.env,
            vec![("CLAUDE_CODE_EFFORT_LEVEL".to_owned(), "high".to_owned())]
        );
        assert_eq!(launch.fingerprint, r#"["high",false,false]"#);
    }

    #[test]
    fn max_is_a_valid_launch_effort() {
        assert_eq!(
            reasoning_launch(&json!("max"), &Map::new(), &Env::new()).args,
            vec!["--effort", "max"]
        );
    }

    #[test]
    fn auto_and_unknown_values_pass_nothing_to_the_cli() {
        for preference in [json!("auto"), json!("bogus"), Value::Null, json!(7)] {
            let launch = reasoning_launch(&preference, &Map::new(), &Env::new());
            assert!(
                launch.args.is_empty() && launch.env.is_empty(),
                "{preference}"
            );
            assert!(launch.fingerprint.starts_with(r#"["auto""#));
        }
    }

    #[test]
    fn the_explicit_fingerprint_follows_ultracode_and_disable_workflows() {
        let provider = object(json!({ "ultracode": true, "disableWorkflows": true }));
        assert_eq!(
            reasoning_launch(&json!("low"), &provider, &Env::new()).fingerprint,
            r#"["low",true,true]"#
        );
    }

    #[test]
    fn the_auto_fingerprint_changes_with_every_launch_time_input() {
        let base = reasoning_launch(&json!("auto"), &Map::new(), &Env::new()).fingerprint;
        assert_eq!(base, r#"["auto",null,false,false,null,null,null]"#);
        let variants = [
            reasoning_launch(
                &json!("auto"),
                &object(json!({ "effortLevel": "medium" })),
                &Env::new(),
            ),
            reasoning_launch(
                &json!("auto"),
                &object(json!({ "ultracode": true })),
                &Env::new(),
            ),
            reasoning_launch(
                &json!("auto"),
                &object(json!({ "disableWorkflows": true })),
                &Env::new(),
            ),
            reasoning_launch(
                &json!("auto"),
                &object(json!({ "env": { "CLAUDE_CODE_EFFORT_LEVEL": "low" } })),
                &Env::new(),
            ),
            reasoning_launch(
                &json!("auto"),
                &Map::new(),
                &Env::new().with("CLAUDE_CODE_EFFORT_LEVEL", "low"),
            ),
            reasoning_launch(
                &json!("auto"),
                &Map::new(),
                &Env::new().with("CLAUDE_CONFIG_DIR", "/x"),
            ),
        ];
        let mut seen = std::collections::HashSet::from([base]);
        for variant in variants {
            assert!(
                seen.insert(variant.fingerprint.clone()),
                "{}",
                variant.fingerprint
            );
        }
    }

    #[test]
    fn provider_credentials_never_enter_the_fingerprint() {
        let provider = object(json!({ "env": { "ANTHROPIC_API_KEY": "sk-secret" } }));
        let launch = reasoning_launch(&json!("auto"), &provider, &Env::new());
        assert!(!launch.fingerprint.contains("sk-secret"));
    }
}
