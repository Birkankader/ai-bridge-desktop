//! UTF-8 console output for the CLI's Bash tool on Windows.
//!
//! Ports `utf8BashEnv` / `toMsysPath` / `bashEnvScriptPath` of `backend/src/core/win-job.ts` and
//! the script `win-bash-env.sh` with their tests (`win-job.test.ts`, `win-bash-env.test.ts`).
//!
//! The CLI's Bash tool decodes its subprocess output as UTF-8, but Windows console programs print
//! localized text in the legacy OEM codepage, so non-ASCII arrives as U+FFFD. Setting the codepage
//! when the CLI is spawned does not survive: it drops back once the CLI launches the tool's own
//! bash. bash sources `$BASH_ENV` on every non-interactive start, which is the one hook that runs
//! inside that bash. [`utf8_bash_env`] points `BASH_ENV` at the script, carrying the user's own
//! hook in `AI_BRIDGE_PREV_BASH_ENV` so the script can source it back.
//!
//! The script is compiled into the app and written to `~/.ai-bridge/bin/win-bash-env.sh` before
//! the first start ([`ensure_script`]): bash has to read it from a real file, and a path without
//! a drive letter or spaces in the app's install folder is not guaranteed.

use crate::cli::Env;
use std::path::{Path, PathBuf};

/// The script, as shipped in the repository (LF line endings, see `.gitattributes`).
pub const SCRIPT: &str = include_str!("win-bash-env.sh");

const SCRIPT_NAME: &str = "win-bash-env.sh";

/// `~/.ai-bridge/bin/win-bash-env.sh`
pub fn script_path(data_dir: &Path) -> PathBuf {
    data_dir.join("bin").join(SCRIPT_NAME)
}

/// Write the script where bash can read it, unless it is there already with this content. `None`
/// when it could not be written - a lost asset must never break chat, it only lets the garbling
/// back in.
pub fn ensure_script(data_dir: &Path) -> Option<PathBuf> {
    let path = script_path(data_dir);
    if std::fs::read_to_string(&path).is_ok_and(|current| current == SCRIPT) {
        return Some(path);
    }
    let parent = path.parent()?;
    std::fs::create_dir_all(parent).ok()?;
    match std::fs::write(&path, SCRIPT) {
        Ok(()) => Some(path),
        Err(error) => {
            tracing::warn!(%error, "could not write the Windows bash env script");
            None
        }
    }
}

/// Rewrite a Windows path into the MSYS form git-bash understands (`C:\a\b` -> `/c/a/b`). bash
/// reads `$BASH_ENV` with its own path rules, so a drive-letter path would not resolve.
pub fn to_msys_path(win32_path: &str) -> String {
    let bytes = win32_path.as_bytes();
    let has_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    if !has_drive {
        return win32_path.replace('\\', "/");
    }
    format!(
        "/{}/{}",
        (bytes[0] as char).to_ascii_lowercase(),
        win32_path[3..].replace('\\', "/")
    )
}

/// The `BASH_ENV` overrides that make the CLI's Bash tool emit UTF-8: `(name, Some(value))` sets,
/// `(name, None)` removes. Nothing when the script is missing.
///
/// Any `BASH_ENV` the user already set is carried in `AI_BRIDGE_PREV_BASH_ENV`. An environment
/// produced by an earlier child can already point at this script; reapplying this adapter retains
/// the user's original hook and never makes the wrapper source itself on every non-interactive
/// Bash startup.
pub fn utf8_bash_env(env: &Env, script: Option<&Path>) -> Vec<(&'static str, Option<String>)> {
    let Some(script) = script else {
        return Vec::new();
    };
    let current = to_msys_path(&script.to_string_lossy());
    let is_current = |value: &str| to_msys_path(value).to_lowercase() == current.to_lowercase();
    let previous = match env.get("BASH_ENV") {
        Some(bash_env) if is_current(bash_env) => env.get("AI_BRIDGE_PREV_BASH_ENV"),
        other => other,
    };
    vec![
        (
            "AI_BRIDGE_PREV_BASH_ENV",
            previous
                .filter(|value| !value.is_empty() && !is_current(value))
                .map(str::to_owned),
        ),
        ("BASH_ENV", Some(current)),
    ]
}

/// Apply [`utf8_bash_env`]'s result to an environment.
pub fn apply(env: &mut Env, overrides: Vec<(&'static str, Option<String>)>) {
    for (name, value) in overrides {
        match value {
            Some(value) => env.set(name, value),
            None => {
                env.remove(name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT_FILE: &str = "C:\\Users\\me\\.ai-bridge\\bin\\win-bash-env.sh";

    fn adapt(env: &Env) -> Env {
        let mut adapted = env.clone();
        apply(
            &mut adapted,
            utf8_bash_env(env, Some(Path::new(SCRIPT_FILE))),
        );
        adapted
    }

    // --- toMsysPath ----------------------------------------------------------------------------

    #[test]
    fn rewrites_a_drive_letter_into_the_form_git_bash_resolves() {
        assert_eq!(
            to_msys_path("C:\\Users\\me\\ccg\\win-bash-env.sh"),
            "/c/Users/me/ccg/win-bash-env.sh"
        );
    }

    #[test]
    fn lowercases_the_drive_letter() {
        assert_eq!(to_msys_path("D:\\tools\\x.sh"), "/d/tools/x.sh");
    }

    #[test]
    fn accepts_a_forward_slash_drive_path() {
        assert_eq!(to_msys_path("C:/Users/me/x.sh"), "/c/Users/me/x.sh");
    }

    #[test]
    fn still_normalizes_separators_on_a_path_that_carries_no_drive_letter() {
        assert_eq!(
            to_msys_path("\\\\server\\share\\x.sh"),
            "//server/share/x.sh"
        );
    }

    // --- utf8BashEnv ---------------------------------------------------------------------------

    #[test]
    fn points_bash_env_at_the_script_in_the_path_form_bash_understands() {
        let result = adapt(&Env::new());
        assert_eq!(
            result.get("BASH_ENV"),
            Some("/c/Users/me/.ai-bridge/bin/win-bash-env.sh")
        );
    }

    #[test]
    fn carries_an_existing_bash_env_aside_so_the_script_can_source_it_back() {
        let result = adapt(&Env::new().with("BASH_ENV", "/home/me/.bashenv"));
        assert_eq!(
            result.get("AI_BRIDGE_PREV_BASH_ENV"),
            Some("/home/me/.bashenv")
        );
        assert!(result.get("BASH_ENV").unwrap().contains("win-bash-env.sh"));
    }

    #[test]
    fn clears_the_previous_hook_variable_when_the_user_had_no_bash_env() {
        let result = adapt(&Env::new().with("AI_BRIDGE_PREV_BASH_ENV", ""));
        assert_eq!(result.get("AI_BRIDGE_PREV_BASH_ENV"), None);
        let overrides = utf8_bash_env(&Env::new(), Some(Path::new(SCRIPT_FILE)));
        assert!(overrides.contains(&("AI_BRIDGE_PREV_BASH_ENV", None)));
    }

    #[test]
    fn preserves_the_original_user_hook_when_adapting_an_already_adapted_environment() {
        let first = adapt(&Env::new().with("BASH_ENV", "/home/me/.bashenv"));
        let second = adapt(&first);
        assert_eq!(second, first);
        assert_ne!(
            second.get("AI_BRIDGE_PREV_BASH_ENV"),
            second.get("BASH_ENV")
        );
    }

    #[test]
    fn never_points_the_previous_hook_at_this_wrapper_even_after_repeated_adaptation() {
        let first = adapt(&Env::new());
        let second = adapt(&first);
        assert_eq!(second.get("BASH_ENV"), first.get("BASH_ENV"));
        assert_eq!(second.get("AI_BRIDGE_PREV_BASH_ENV"), None);
        let mut stale = first.clone();
        stale.set("AI_BRIDGE_PREV_BASH_ENV", first.get("BASH_ENV").unwrap());
        assert_eq!(adapt(&stale).get("AI_BRIDGE_PREV_BASH_ENV"), None);
    }

    #[test]
    fn recognizes_native_and_msys_spellings_of_the_same_windows_wrapper() {
        let result = adapt(
            &Env::new()
                .with("BASH_ENV", SCRIPT_FILE)
                .with("AI_BRIDGE_PREV_BASH_ENV", "/home/me/.bashenv"),
        );
        assert_eq!(
            result.get("AI_BRIDGE_PREV_BASH_ENV"),
            Some("/home/me/.bashenv")
        );
        let upper = Env::new().with("BASH_ENV", result.get("BASH_ENV").unwrap().to_uppercase());
        assert_eq!(adapt(&upper).get("AI_BRIDGE_PREV_BASH_ENV"), None);
    }

    #[test]
    fn does_nothing_when_the_script_is_missing() {
        // A lost asset must never break chat.
        assert!(utf8_bash_env(&Env::new().with("BASH_ENV", "/x"), None).is_empty());
    }

    #[test]
    fn writes_the_script_once_and_rewrites_it_when_it_differs() {
        let dir = tempfile::tempdir().unwrap();
        let path = ensure_script(dir.path()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), SCRIPT);
        assert!(path.ends_with("bin/win-bash-env.sh") || path.ends_with("bin\\win-bash-env.sh"));
        std::fs::write(&path, "tampered").unwrap();
        ensure_script(dir.path()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), SCRIPT);
        assert!(
            !SCRIPT.contains('\r'),
            "bash rejects a CR at the end of a line"
        );
    }

    // --- the shipped script, in a real bash --------------------------------------------------

    #[cfg(unix)]
    mod real_bash {
        use super::*;
        use std::process::Command;

        const WRAPPER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/chat/win-bash-env.sh");

        fn source(previous: &str, repeat: bool) -> String {
            let command = format!(
                r#"
source_depth=0
function .() {{
  source_depth=$((source_depth + 1))
  if [ "$source_depth" -gt 8 ]; then exit 77; fi
  builtin . "$@"
  source_depth=$((source_depth - 1))
}}
codepage_calls=0
original_calls=0
legacy_calls=0
function chcp.com() {{ codepage_calls=$((codepage_calls + 1)); }}
export AI_BRIDGE_PREV_BASH_ENV="$2"
. "$1"
{}
printf 'codepage=%s original=%s legacy=%s previous=%s\n' "$codepage_calls" "$original_calls" "$legacy_calls" "$AI_BRIDGE_PREV_BASH_ENV"
"#,
                if repeat { r#". "$1""# } else { "" }
            );
            let output = Command::new("/bin/bash")
                .args([
                    "--noprofile",
                    "--norc",
                    "-c",
                    &command,
                    "source-probe",
                    WRAPPER,
                    previous,
                ])
                .env_remove("BASH_ENV")
                .env_remove("AI_BRIDGE_PREV_BASH_ENV")
                .env_remove("AI_BRIDGE_BASH_ENV_ACTIVE")
                .output()
                .expect("bash");
            String::from_utf8_lossy(&output.stdout).into_owned()
        }

        #[test]
        fn does_not_recurse_when_the_previous_hook_is_the_current_wrapper() {
            assert!(source(WRAPPER, false).contains("codepage=1 original=0 legacy=0"));
        }

        #[test]
        fn prevents_an_older_wrapper_from_sourcing_itself_through_the_inherited_variable() {
            let dir = tempfile::tempdir().unwrap();
            let old = dir.path().join("old-wrapper.sh");
            std::fs::write(
                &old,
                "if [ -n \"$AI_BRIDGE_PREV_BASH_ENV\" ]; then . \"$AI_BRIDGE_PREV_BASH_ENV\"; fi\nlegacy_calls=$((legacy_calls + 1))\n",
            )
            .unwrap();
            let old = old.to_string_lossy().into_owned();
            assert!(source(&old, false)
                .contains(&format!("codepage=1 original=0 legacy=1 previous={old}")));
        }

        #[test]
        fn runs_and_preserves_a_genuine_user_hook_on_each_independent_source() {
            let dir = tempfile::tempdir().unwrap();
            let original = dir.path().join("user hook.sh");
            std::fs::write(&original, "original_calls=$((original_calls + 1))\n").unwrap();
            let original = original.to_string_lossy().into_owned();
            assert!(source(&original, true).contains(&format!(
                "codepage=2 original=2 legacy=0 previous={original}"
            )));
        }
    }
}
