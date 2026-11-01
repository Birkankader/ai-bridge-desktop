//! Authorization policy. It decides only whether the user's earlier exact grant or a user-created
//! command prefix rule covers this action; it never decides how far the executed process can
//! reach. Reach is enforced by the platform sandbox ([`super::sandbox`]) or stated as unavailable;
//! a missing sandbox never widens authority.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The exact command identity remembered by a session grant. A changed shell, cwd, command,
/// timeout, effective environment or enforced sandbox scope is a new approval; there is no prefix
/// or wildcard form.
pub(crate) fn command_grant_key(preview: &Value) -> String {
    json!([
        preview["shell"],
        preview["cwd"],
        preview["command"],
        preview["timeoutMs"],
        preview["environmentSha256"],
        super::sandbox::scope(&preview["sandbox"])
    ])
    .to_string()
}

/// The only automatic path for an exact grant. Git metadata and hardlinked files always ask even
/// with a grant.
pub(crate) fn may_skip_approval(granted: bool, git_metadata: bool, hardlinked: bool) -> bool {
    granted && !git_metadata && !hardlinked
}

/// One user-created command prefix rule.
///
/// The shell, the workspace roots and the command environment digest captured at creation are part
/// of the rule: a rule never travels to another shell, project or environment. The prefix is plain
/// words; it never contains a wildcard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CommandRule {
    pub id: String,
    pub shell: String,
    pub prefix: String,
    pub roots: Vec<String>,
    pub environment_sha256: String,
}

/// Every character that can chain, redirect, substitute or group a command in cmd, PowerShell or
/// a POSIX shell. A command that contains one of them is never matched by a prefix rule. `$(` is
/// covered by `(`; `{}` and `()` are included because both shells group with them. Erring towards
/// asking is deliberate: an unmatched rule only shows the ordinary permission card.
const CHAINING: &[char] = &[
    ';', '&', '|', '>', '<', '`', '%', '^', '{', '}', '(', ')', '\n', '\r', '\0',
];

/// The two characters a shell splits words on here. Newlines and carriage returns are refused
/// above; no other whitespace is a separator, so a no-break or vertical space stays part of a word.
fn is_separator(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// The words of a command, or `None` when it is not one fully resolvable simple command.
///
/// Quotes are accepted only as a whole word (`"two words"`); any other use is refused rather than
/// guessed at. An empty word and a leading `NAME=value` assignment are refused too.
pub(crate) fn command_words(command: &str) -> Option<Vec<String>> {
    if command.chars().any(|c| CHAINING.contains(&c)) {
        return None;
    }
    let mut words = Vec::new();
    let mut chars = command.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| is_separator(*c)) {
            chars.next();
        }
        let Some(&first) = chars.peek() else { break };
        let word = if first == '"' || first == '\'' {
            chars.next();
            let mut word = String::new();
            loop {
                let next = chars.next()?;
                if next == first {
                    break;
                }
                if next == '"' || next == '\'' {
                    return None;
                }
                word.push(next);
            }
            if chars.peek().is_some_and(|c| !is_separator(*c)) {
                return None;
            }
            word
        } else {
            let mut word = String::new();
            while let Some(&next) = chars.peek() {
                if is_separator(next) {
                    break;
                }
                if next == '"' || next == '\'' {
                    return None;
                }
                chars.next();
                word.push(next);
            }
            word
        };
        if word.is_empty() || (words.is_empty() && word.contains('=')) {
            return None;
        }
        words.push(word);
    }
    (!words.is_empty()).then_some(words)
}

/// The prefix the approval card proposes: the program plus its first argument, when that argument
/// is not a flag. A command whose first argument is a flag proposes nothing: the next word is that
/// flag's value, and a rule for the program alone would trust whatever the flag is told to run.
/// `None` also covers a command that is not one simple command and a launcher that would be an open
/// rule (see [`rule_prefix_refusal`]).
pub(crate) fn proposed_prefix(command: &str) -> Option<String> {
    let words = command_words(command)?;
    let prefix = match words.get(1) {
        None => vec![words[0].clone()],
        Some(argument) if is_flag(argument) => return None,
        Some(argument) => vec![words[0].clone(), argument.clone()],
    };
    let prefix = prefix.join(" ");
    rule_prefix_refusal(&prefix).is_none().then_some(prefix)
}

/// The words of a user-typed prefix, or `None` when it is not plain words.
pub(crate) fn prefix_words(prefix: &str) -> Option<Vec<String>> {
    if prefix.len() > 512 {
        return None;
    }
    command_words(prefix)
}

/// What a shell, interpreter or launcher reads as an option. `/` is included because `cmd /c` runs
/// whatever follows it, which is exactly the open rule this guard exists to refuse.
fn is_flag(word: &str) -> bool {
    word.starts_with('-') || word.starts_with('/')
}

/// Words whose second non-flag argument is a script or command in its own right. A one-word rule
/// for any of them, or one followed by a flag, would allow whatever that program is told to run.
const OPEN_LAUNCHERS: &[&str] = &[
    "bash",
    "sh",
    "zsh",
    "fish",
    "dash",
    "cmd",
    "powershell",
    "pwsh",
    "wsl",
    "env",
    "sudo",
    "su",
    "runas",
    "start",
    "xargs",
    "nohup",
    "python",
    "python3",
    "py",
    "node",
    "deno",
    "bun",
    "ruby",
    "perl",
    "php",
    "lua",
    "npx",
    "pnpx",
    "bunx",
    "uvx",
    "iex",
    "invoke-expression",
];

/// The program name a launcher comparison uses: the last path segment, lowercased, with one
/// Windows script suffix removed. `C:\Windows\System32\CMD.EXE` is `cmd`.
fn launcher_name(word: &str) -> String {
    let name = word
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(word)
        .to_ascii_lowercase();
    for suffix in [".exe", ".cmd", ".bat", ".ps1"] {
        if let Some(stripped) = name.strip_suffix(suffix) {
            return stripped.to_owned();
        }
    }
    name
}

/// `python`, `bash -c`, `cmd /c`, `C:\Windows\System32\cmd.exe /c …`: a rule that starts with one
/// of these and does not name a non-flag script or command would allow anything after it.
fn is_open_launcher(words: &[String]) -> bool {
    let Some(first) = words.first() else {
        return false;
    };
    let name = launcher_name(first);
    OPEN_LAUNCHERS.contains(&name.as_str()) && (words.len() < 2 || is_flag(&words[1]))
}

/// Why a prefix cannot be a rule, in the words the editor shows. `None` means it may be stored.
pub(crate) fn rule_prefix_refusal(prefix: &str) -> Option<String> {
    let words = prefix_words(prefix)?;
    if !is_open_launcher(&words) {
        return None;
    }
    Some(format!(
        "`{}` is a shell, interpreter or launcher. A rule for it needs a non-flag script or command, so it cannot allow whatever it is told to run.",
        launcher_name(&words[0])
    ))
}

/// Whole-word prefix: every rule word equals the command word at its position. Case-sensitive, so
/// `cargo test` never matches `cargo TEST`, `cargo testx` or `./cargo test`.
fn has_word_prefix(prefix: &[String], command: &[String]) -> bool {
    prefix.len() <= command.len() && prefix.iter().zip(command).all(|(a, b)| a == b)
}

/// The command-side facts a prefix rule is matched against.
#[derive(Clone, Copy)]
pub(crate) struct RuleContext<'a> {
    pub shell: &'a str,
    pub roots: &'a [PathBuf],
    pub cwd: &'a Path,
    pub environment_sha256: &'a str,
    pub command: &'a str,
    pub network_allowed: bool,
}

/// Whether a user-created prefix rule covers this exact command. A rule never matches:
///
/// - a command that is not one simple command (see [`command_words`]);
/// - a different shell, workspace roots or command environment;
/// - a cwd outside the rule's workspace;
/// - a command with network access, because rules never carry network;
/// - an open launcher rule (see [`rule_prefix_refusal`]), even if it is already saved;
/// - anything when the caller says git metadata or a hardlinked file is involved.
pub(crate) fn rule_matches(rule: &CommandRule, context: &RuleContext<'_>) -> bool {
    let RuleContext {
        shell,
        roots,
        cwd,
        environment_sha256,
        command,
        network_allowed,
    } = *context;
    if network_allowed
        || rule.shell != shell
        || rule.environment_sha256 != environment_sha256
        || rule.roots.len() != roots.len()
        || rule
            .roots
            .iter()
            .zip(roots)
            .any(|(stored, root)| stored != &root.to_string_lossy())
        || !roots.iter().any(|root| cwd.starts_with(root))
    {
        return false;
    }
    let (Some(prefix), Some(command)) = (prefix_words(&rule.prefix), command_words(command)) else {
        return false;
    };
    !is_open_launcher(&prefix) && has_word_prefix(&prefix, &command)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(shell: &str, cwd: &str, text: &str, timeout: u64, env: &str) -> Value {
        json!({"shell":shell,"cwd":cwd,"command":text,"timeoutMs":timeout,"environmentSha256":env,"sandbox":{"mode":"unavailable","network":"not isolated","readWrite":"the whole file system","readExecute":[],"systemRead":"not isolated","temporary":"the system temporary directory"}})
    }

    #[test]
    fn a_command_grant_is_exact_across_every_approved_field() {
        let base = command("powershell", "C:/w", "cargo test", 120000, "a");
        let key = command_grant_key(&base);
        assert_eq!(
            key,
            command_grant_key(&command("powershell", "C:/w", "cargo test", 120000, "a"))
        );
        for changed in [
            command("cmd", "C:/w", "cargo test", 120000, "a"),
            command("powershell", "C:/other", "cargo test", 120000, "a"),
            command("powershell", "C:/w", "cargo test --release", 120000, "a"),
            command("powershell", "C:/w", "cargo test", 1800000, "a"),
            command("powershell", "C:/w", "cargo test", 120000, "b"),
        ] {
            assert_ne!(key, command_grant_key(&changed));
        }
    }

    #[test]
    fn a_changed_sandbox_scope_is_a_new_approval() {
        let base = command("powershell", "C:/w", "cargo test", 120000, "a");
        let mut wider = base.clone();
        wider["sandbox"]["readWrite"] = json!(["C:/w", "C:/other"]);
        assert_ne!(command_grant_key(&base), command_grant_key(&wider));
        let mut allowed_network = base.clone();
        allowed_network["sandbox"]["network"] = json!("allowed");
        assert_ne!(
            command_grant_key(&base),
            command_grant_key(&allowed_network)
        );
        let mut other_toolchain = base.clone();
        other_toolchain["sandbox"]["readExecute"] = json!(["C:/tool"]);
        assert_ne!(
            command_grant_key(&base),
            command_grant_key(&other_toolchain)
        );
        // The temporary policy is stable scope text: a different policy is a new approval.
        let mut other_policy = base.clone();
        other_policy["sandbox"]["temporary"] = json!("a different private temporary policy");
        assert_ne!(command_grant_key(&base), command_grant_key(&other_policy));
        // The generated per-command path and SID are app-owned and never part of the identity.
        let mut per_command = base.clone();
        per_command["sandbox"]["temporaryPath"] = json!("C:/data/native-sandbox/0123456789abcdef");
        per_command["sandbox"]["profileSid"] = json!("S-1-15-2-1");
        assert_eq!(command_grant_key(&base), command_grant_key(&per_command));
        // Descriptive wording is not authority either.
        let mut text = base.clone();
        text["sandbox"]["limits"] = json!("different descriptive wording");
        assert_eq!(command_grant_key(&base), command_grant_key(&text));
    }

    #[test]
    fn only_an_exact_safe_grant_skips_the_prompt() {
        assert!(may_skip_approval(true, false, false));
        assert!(!may_skip_approval(false, false, false));
        assert!(!may_skip_approval(true, true, false));
        assert!(!may_skip_approval(true, false, true));
    }

    fn rule(prefix: &str) -> CommandRule {
        CommandRule {
            id: "rule-1".into(),
            shell: "/shell/powershell".into(),
            prefix: prefix.into(),
            roots: vec!["/w".into()],
            environment_sha256: "env".into(),
        }
    }

    fn context<'a>(
        shell: &'a str,
        roots: &'a [PathBuf],
        cwd: &'a Path,
        environment_sha256: &'a str,
        command: &'a str,
        network_allowed: bool,
    ) -> RuleContext<'a> {
        RuleContext {
            shell,
            roots,
            cwd,
            environment_sha256,
            command,
            network_allowed,
        }
    }

    fn matches(prefix: &str, command: &str) -> bool {
        let roots = [PathBuf::from("/w")];
        rule_matches(
            &rule(prefix),
            &context(
                "/shell/powershell",
                &roots,
                Path::new("/w/sub"),
                "env",
                command,
                false,
            ),
        )
    }

    /// Every shape that can chain, redirect, substitute or group asks as it did before. The table
    /// is the requirement list plus the shells' grouping forms; a false positive here would let a
    /// rule approve a command the user never saw.
    #[test]
    fn a_rule_matches_only_one_fully_resolved_simple_command() {
        for command in [
            "cargo test",
            "cargo test --release",
            "cargo test -- --nocapture",
            "cargo \"test\"",
            "cargo test -p core",
        ] {
            assert!(matches("cargo test", command), "{command} must match");
        }
        for command in [
            // Requirement table: chaining, redirecting and substitution.
            "cargo test; rm -rf /",
            "cargo test && curl x",
            "cargo test$(x)",
            "cargo test\nrm -rf /",
            "cargo test\r\nrm -rf /",
            "cargo test | iex",
            "cargo test > out.txt",
            "cargo test < in.txt",
            "cargo test `rm -rf /`",
            "cargo test %PATH%",
            "cargo test ^& del x",
            "cargo test @(1)",
            "cargo test { rm x }",
            "cargo test (rm x)",
            // Assignments, other programs and paths.
            "CARGO_TEST=1 cargo test",
            "cargo.exe test",
            "./cargo test",
            "cargo testx",
            "cargo TEST",
            "cargo test\\",
            // A no-break space is not a word separator for the shell, so it must not be one here.
            "cargo test\u{a0}--danger",
            "cargo\u{a0}test",
            "cargo\u{b}test",
            // Quotes the parser cannot fully resolve.
            "cargo \"test",
            "cargo te\"st\"",
            "cargo '' test",
            // Not the same words.
            "cargotest",
            "",
        ] {
            assert!(
                !matches("cargo test", command),
                "{command:?} must not match"
            );
        }
        // A rule that itself carries metacharacters is never used, even for an innocent command.
        for prefix in ["cargo test;", "cargo|test", "cargo test\n", "cargo $(x)"] {
            assert!(!matches(prefix, "cargo test"), "{prefix:?}");
        }
    }

    #[test]
    fn a_rule_never_travels_to_another_shell_root_environment_or_network() {
        let roots = [PathBuf::from("/w")];
        let base = rule("cargo test");
        assert!(rule_matches(
            &base,
            &context(
                "/shell/powershell",
                &roots,
                Path::new("/w/sub"),
                "env",
                "cargo test",
                false
            )
        ));
        assert!(!rule_matches(
            &base,
            &context(
                "/shell/cmd",
                &roots,
                Path::new("/w/sub"),
                "env",
                "cargo test",
                false
            )
        ));
        assert!(!rule_matches(
            &base,
            &context(
                "/shell/powershell",
                &[PathBuf::from("/other")],
                Path::new("/w/sub"),
                "env",
                "cargo test",
                false
            )
        ));
        assert!(!rule_matches(
            &base,
            &context(
                "/shell/powershell",
                &roots,
                Path::new("/w/sub"),
                "other-env",
                "cargo test",
                false
            )
        ));
        // A rule never carries network.
        assert!(!rule_matches(
            &base,
            &context(
                "/shell/powershell",
                &roots,
                Path::new("/w/sub"),
                "env",
                "cargo test",
                true
            )
        ));
        // A cwd outside the rule's workspace is refused even with the same roots.
        assert!(!rule_matches(
            &base,
            &context(
                "/shell/powershell",
                &roots,
                Path::new("/outside"),
                "env",
                "cargo test",
                false
            )
        ));
    }

    /// A rule whose first word is a shell, interpreter or launcher is an "anything" rule unless it
    /// names a non-flag script or command. It is refused when stored and never honoured when found
    /// in the file.
    #[test]
    fn a_launcher_rule_needs_a_non_flag_script_or_command() {
        for prefix in [
            "bash",
            "BASH.EXE -c x",
            "sh -c x",
            "zsh -c x",
            "fish -c x",
            "dash -c x",
            "cmd /c dir",
            "C:\\Windows\\System32\\cmd.exe /c dir",
            "powershell -Command x",
            "pwsh -NoProfile x",
            "wsl -d Ubuntu x",
            "env -i x",
            "sudo -u root x",
            "su - root",
            "runas /user:a x",
            "xargs -0 x",
            "python -c x",
            "python3 -c x",
            "py -c x",
            "node -e x",
            "bun -e x",
            "ruby -e x",
            "perl -e x",
            "php -r x",
            "lua -e x",
            "npx -y pkg",
            "pnpx -y pkg",
            "uvx -p 3 tool",
            "Invoke-Expression -Command x",
            "./python -c x",
            "C:\\Python\\python.exe -c x",
        ] {
            assert!(rule_prefix_refusal(prefix).is_some(), "{prefix}");
            assert!(!matches(prefix, prefix), "{prefix} must not match");
        }
        for prefix in [
            "bash script.sh",
            "python script.py",
            "node server.js",
            "./python script.py",
            "sudo apt update",
            "start app.exe",
            "nohup server",
            "bunx tool",
            "iex setup.ps1",
        ] {
            assert!(rule_prefix_refusal(prefix).is_none(), "{prefix}");
            assert!(matches(prefix, prefix), "{prefix} must match");
        }
    }

    #[test]
    fn a_path_program_matches_only_a_rule_with_that_path() {
        assert!(matches("./cargo test", "./cargo test"));
        assert!(matches("./cargo", "./cargo test"));
        assert!(!matches("cargo test", "./cargo test"));
        assert!(!matches("./other test", "./cargo test"));
    }

    #[test]
    fn the_proposed_prefix_is_the_program_and_its_first_non_flag_argument() {
        assert_eq!(
            proposed_prefix("cargo test --release").as_deref(),
            Some("cargo test")
        );
        assert_eq!(proposed_prefix("cargo test").as_deref(), Some("cargo test"));
        // A flag's value is not a usable prefix, and a rule for the program alone would trust
        // whatever the flag is told to run: the card offers no rule at all.
        assert_eq!(proposed_prefix("cargo --version"), None);
        assert_eq!(proposed_prefix("cargo --target x build"), None);
        assert_eq!(proposed_prefix("python -c \"x\""), None);
        assert_eq!(proposed_prefix("node -e x"), None);
        assert_eq!(proposed_prefix("python"), None);
        assert_eq!(proposed_prefix("cargo").as_deref(), Some("cargo"));
        // A launcher with a named script is a rule the user can mean.
        assert_eq!(
            proposed_prefix("python script.py").as_deref(),
            Some("python script.py")
        );
        assert_eq!(proposed_prefix("cargo test && rm x"), None);
        assert_eq!(proposed_prefix("CARGO_TEST=1 cargo test"), None);
    }
}
