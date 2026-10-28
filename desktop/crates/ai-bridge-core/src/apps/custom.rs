//! A user-configured editor: an executable (or macOS `.app`) plus an argument template.
//!
//! Ports `backend/src/core/features/appDetection/customIntegration.ts` and its tests. The
//! `openFilesWithCustom` setting holds `{ path, arguments }`; occurrences of `%TARGET_PATH%` in the
//! arguments are replaced with the file to open. Shell-free by construction: the arguments are
//! split into argv here and the program is started with that argv, so a file name can never inject
//! a command.

use super::detect::Os;
use crate::cli::command::Command;
use std::path::Path;

/// Token in a custom integration's arguments replaced by the target path.
pub const TARGET_PATH_ARGUMENT: &str = "%TARGET_PATH%";

/// Extensions the program can start directly on Windows. Wrappers like `.bat`, `.cmd` and `.ps1`
/// need a shell and are deliberately excluded.
const WINDOWS_EXECUTABLE_EXTENSIONS: [&str; 2] = ["exe", "com"];

/// `parseCustomIntegrationArguments`: split an arguments string into argv, honouring single and
/// double quotes. No shell and no external parser; an unterminated quote is an ordinary
/// character, like the regular expression `"([^"]*)"|'([^']*)'|(\S+)` it comes from.
pub fn parse_custom_integration_arguments(input: &str) -> Vec<String> {
    let chars: Vec<char> = input.chars().collect();
    let mut argv = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '"' || c == '\'' {
            if let Some(close) = chars[i + 1..].iter().position(|&x| x == c) {
                argv.push(chars[i + 1..i + 1 + close].iter().collect());
                i += close + 2;
                continue;
            }
        }
        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        argv.push(chars[start..i].iter().collect());
    }
    argv
}

/// `expandTargetPathArgument`: replace every [`TARGET_PATH_ARGUMENT`] token in argv.
pub fn expand_target_path_argument(argv: &[String], target_path: &str) -> Vec<String> {
    argv.iter()
        .map(|arg| arg.replace(TARGET_PATH_ARGUMENT, target_path))
        .collect()
}

/// `hasTargetPathArgument`: whether argv references the placeholder at all.
pub fn has_target_path_argument(argv: &[String]) -> bool {
    argv.iter().any(|a| a.contains(TARGET_PATH_ARGUMENT))
}

/// `CustomPathValidation`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomPathValidation {
    pub is_valid: bool,
    /// Present when the path is a macOS `.app` and its bundle id was resolved.
    pub bundle_id: Option<String>,
}

impl CustomPathValidation {
    fn invalid() -> Self {
        Self {
            is_valid: false,
            bundle_id: None,
        }
    }
}

/// macOS: a `.app` bundle's identifier from its metadata.
async fn mac_app_bundle_id(app_path: &str) -> Option<String> {
    if !app_path.ends_with(".app") {
        return None;
    }
    let output = Command::new(
        "mdls",
        vec![
            "-name".into(),
            "kMDItemCFBundleIdentifier".into(),
            "-raw".into(),
            app_path.to_owned(),
        ],
    )
    .exec()
    .await
    .ok()?;
    let id = output.stdout.trim();
    (!id.is_empty() && id != "(null)").then(|| id.to_owned())
}

#[cfg(unix)]
fn can_execute(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn can_execute(path: &Path) -> bool {
    // `X_OK` is `F_OK` on Windows; the extension rule below is what narrows it.
    path.exists()
}

/// `validateCustomIntegrationPath`: on macOS a `.app` bundle is valid (its bundle id is resolved so
/// it can be launched by id); elsewhere the path must be an executable file, and on Windows a
/// `.exe` or `.com` that can be started directly.
pub async fn validate_custom_integration_path(path: &str, os: Os) -> CustomPathValidation {
    if path.is_empty() {
        return CustomPathValidation::invalid();
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return CustomPathValidation::invalid();
    };
    let target = Path::new(path);
    let has_launchable_extension = os != Os::Windows
        || target
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| WINDOWS_EXECUTABLE_EXTENSIONS.contains(&e.to_lowercase().as_str()));
    let is_executable_file = (meta.is_file() || meta.file_type().is_symlink())
        && can_execute(target)
        && has_launchable_extension;

    if os == Os::Mac && !is_executable_file && meta.is_dir() {
        let bundle_id = mac_app_bundle_id(path).await;
        return CustomPathValidation {
            is_valid: bundle_id.is_some(),
            bundle_id,
        };
    }
    CustomPathValidation {
        is_valid: is_executable_file,
        bundle_id: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn the_token_is_target_path() {
        assert_eq!(TARGET_PATH_ARGUMENT, "%TARGET_PATH%");
    }

    // -- parseCustomIntegrationArguments ------------------------------------------------

    #[test]
    fn splits_plain_space_separated_arguments() {
        assert_eq!(
            parse_custom_integration_arguments("foo bar baz"),
            argv(&["foo", "bar", "baz"])
        );
    }

    #[test]
    fn keeps_a_double_quoted_argument_with_spaces_as_one_token() {
        assert_eq!(
            parse_custom_integration_arguments("\"foo bar\" baz"),
            argv(&["foo bar", "baz"])
        );
    }

    #[test]
    fn keeps_a_single_quoted_argument_with_spaces_as_one_token() {
        assert_eq!(
            parse_custom_integration_arguments("'foo bar' baz"),
            argv(&["foo bar", "baz"])
        );
    }

    #[test]
    fn parses_the_target_path_token_when_quoted() {
        assert_eq!(
            parse_custom_integration_arguments("--wait \"%TARGET_PATH%\""),
            argv(&["--wait", "%TARGET_PATH%"])
        );
    }

    #[test]
    fn returns_nothing_for_an_empty_string() {
        assert!(parse_custom_integration_arguments("").is_empty());
    }

    #[test]
    fn collapses_repeated_whitespace_between_tokens() {
        assert_eq!(
            parse_custom_integration_arguments("  foo    bar  "),
            argv(&["foo", "bar"])
        );
    }

    #[test]
    fn an_empty_quoted_argument_is_kept() {
        assert_eq!(
            parse_custom_integration_arguments("a \"\" b"),
            argv(&["a", "", "b"])
        );
    }

    #[test]
    fn an_unterminated_quote_is_an_ordinary_character() {
        assert_eq!(
            parse_custom_integration_arguments("\"unterminated arg"),
            argv(&["\"unterminated", "arg"])
        );
    }

    #[test]
    fn a_quote_inside_a_word_does_not_start_a_quoted_token() {
        assert_eq!(
            parse_custom_integration_arguments("--file=\"a b\""),
            argv(&["--file=\"a", "b\""])
        );
    }

    // -- expandTargetPathArgument ------------------------------------------------------------

    #[test]
    fn replaces_an_entry_that_is_exactly_the_token() {
        assert_eq!(
            expand_target_path_argument(&argv(&["%TARGET_PATH%"]), "/tmp/file.ts"),
            argv(&["/tmp/file.ts"])
        );
    }

    #[test]
    fn replaces_the_token_embedded_in_a_larger_argument() {
        assert_eq!(
            expand_target_path_argument(&argv(&["--file=%TARGET_PATH%"]), "/tmp/file.ts"),
            argv(&["--file=/tmp/file.ts"])
        );
    }

    #[test]
    fn replaces_multiple_occurrences_in_one_argument() {
        assert_eq!(
            expand_target_path_argument(&argv(&["%TARGET_PATH%/%TARGET_PATH%"]), "p"),
            argv(&["p/p"])
        );
    }

    #[test]
    fn leaves_arguments_without_the_token_unchanged() {
        assert_eq!(
            expand_target_path_argument(&argv(&["--wait", "-n"]), "/tmp/file.ts"),
            argv(&["--wait", "-n"])
        );
    }

    #[test]
    fn expands_across_a_full_argv_preserving_the_others() {
        assert_eq!(
            expand_target_path_argument(
                &argv(&["--wait", "%TARGET_PATH%", "--reuse-window"]),
                "/tmp/file.ts"
            ),
            argv(&["--wait", "/tmp/file.ts", "--reuse-window"])
        );
    }

    #[test]
    fn a_path_with_spaces_stays_one_argument() {
        assert_eq!(
            expand_target_path_argument(&argv(&["%TARGET_PATH%"]), "/tmp/my file.ts"),
            argv(&["/tmp/my file.ts"])
        );
    }

    // -- hasTargetPathArgument ------------------------------------------------------------------

    #[test]
    fn detects_the_token_alone_embedded_or_absent() {
        assert!(has_target_path_argument(&argv(&[
            "--wait",
            "%TARGET_PATH%"
        ])));
        assert!(has_target_path_argument(&argv(&["--file=%TARGET_PATH%"])));
        assert!(!has_target_path_argument(&argv(&["--wait", "-n"])));
        assert!(!has_target_path_argument(&[]));
    }

    // -- validateCustomIntegrationPath ------------------------------------------------------------

    fn file_with_mode(dir: &Path, name: &str, executable: bool) -> String {
        let path = dir.join(name);
        std::fs::write(&path, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = if executable { 0o755 } else { 0o644 };
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        #[cfg(not(unix))]
        let _ = executable;
        path.to_string_lossy().into_owned()
    }

    #[tokio::test]
    async fn an_empty_path_is_invalid() {
        assert_eq!(
            validate_custom_integration_path("", Os::Linux).await,
            CustomPathValidation::invalid()
        );
    }

    #[tokio::test]
    async fn a_missing_path_is_invalid() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("no-such-file");
        assert!(
            !validate_custom_integration_path(missing.to_str().unwrap(), Os::Mac)
                .await
                .is_valid
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_executable_regular_file_is_valid_on_linux() {
        let dir = tempfile::tempdir().unwrap();
        let path = file_with_mode(dir.path(), "subl", true);
        let result = validate_custom_integration_path(&path, Os::Linux).await;
        assert_eq!(
            result,
            CustomPathValidation {
                is_valid: true,
                bundle_id: None
            }
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_file_without_the_execute_bit_is_invalid_on_linux() {
        let dir = tempfile::tempdir().unwrap();
        let path = file_with_mode(dir.path(), "subl", false);
        assert!(
            !validate_custom_integration_path(&path, Os::Linux)
                .await
                .is_valid
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_executable_symlink_is_valid() {
        let dir = tempfile::tempdir().unwrap();
        let target = file_with_mode(dir.path(), "subl", true);
        let link = dir.path().join("subl-symlink");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(
            validate_custom_integration_path(link.to_str().unwrap(), Os::Linux)
                .await
                .is_valid
        );
    }

    #[tokio::test]
    async fn on_windows_only_exe_and_com_are_launchable() {
        let dir = tempfile::tempdir().unwrap();
        let exe = file_with_mode(dir.path(), "subl.exe", true);
        let upper = file_with_mode(dir.path(), "SUBL.EXE", true);
        let com = file_with_mode(dir.path(), "tool.com", true);
        let bat = file_with_mode(dir.path(), "launch.bat", true);
        let cmd = file_with_mode(dir.path(), "launch.cmd", true);
        for ok in [&exe, &upper, &com] {
            assert!(
                validate_custom_integration_path(ok, Os::Windows)
                    .await
                    .is_valid,
                "{ok}"
            );
        }
        for wrapper in [&bat, &cmd] {
            assert!(
                !validate_custom_integration_path(wrapper, Os::Windows)
                    .await
                    .is_valid,
                "{wrapper}"
            );
        }
    }

    #[tokio::test]
    async fn a_directory_is_invalid_except_a_mac_app_with_a_bundle_id() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("JustAFolder");
        std::fs::create_dir(&folder).unwrap();
        // Not a .app: no bundle id is asked for, so it is invalid on macOS too.
        assert_eq!(
            validate_custom_integration_path(folder.to_str().unwrap(), Os::Mac).await,
            CustomPathValidation::invalid()
        );
        // A directory on another platform is never valid.
        let app = dir.path().join("some-dir.app");
        std::fs::create_dir(&app).unwrap();
        assert!(
            !validate_custom_integration_path(app.to_str().unwrap(), Os::Linux)
                .await
                .is_valid
        );
        assert!(
            !validate_custom_integration_path(app.to_str().unwrap(), Os::Windows)
                .await
                .is_valid
        );
    }
}
