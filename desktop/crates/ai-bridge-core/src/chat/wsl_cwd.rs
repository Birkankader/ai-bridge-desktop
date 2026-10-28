//! A working directory a WSL project hands the CLI.
//!
//! Ports `parseUncPath`, `toWslPath` and `resolveWslCwd` of `backend/src/core/wsl-path.ts` (and
//! their tests in `wsl-path.test.ts`; `isWslUncPath` is [`crate::sessions::wsl_path`]).
//!
//! On a Windows host a WSL project (`\\wsl.localhost\Ubuntu\home\me\proj`) cannot be reached:
//! `cmd.exe` rejects the UNC cwd and the CLI would pick PowerShell over bash. The driver declines
//! to start there and says why (issue #57). On Linux, in a distro, the same UNC path does not
//! exist; [`resolve_wsl_cwd`] converts it to the inner Linux path before the CLI is started in it.

use crate::sessions::wsl_path::is_wsl_unc_path;

/// A WSL location parsed out of a Windows UNC path: which distro, and where inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WslLocation {
    pub distro: String,
    pub linux_path: String,
}

/// Parse a WSL UNC path into its distro and inner Linux path.
///
/// `\\wsl.localhost\Ubuntu\home\user\proj` -> `Ubuntu` + `/home/user/proj`;
/// `\\wsl$\NixOS\home\maicol07` -> `NixOS` + `/home/maicol07`; `\\wsl.localhost\Ubuntu` ->
/// `Ubuntu` + `/`. The distro keeps its original casing (ids are case-sensitive to `wsl -d`); only
/// the host prefix is matched case-insensitively. `None` when the path is not a WSL UNC path.
pub fn parse_unc_path(unc_path: &str) -> Option<WslLocation> {
    if !is_wsl_unc_path(unc_path) {
        return None;
    }
    let normalized = unc_path.replace('\\', "/");
    // Drop the leading "//<host>/", preserving the original casing of the distro id.
    let after_slashes = normalized.get(2..)?;
    let (_, rest) = after_slashes.split_once('/')?;
    let mut segments = rest.split('/').filter(|segment| !segment.is_empty());
    let distro = segments.next()?.to_owned();
    let inner: Vec<&str> = segments.collect();
    let linux_path = if inner.is_empty() {
        "/".to_owned()
    } else {
        format!("/{}", inner.join("/"))
    };
    Some(WslLocation { distro, linux_path })
}

/// Convert a Windows-side path to the path WSL sees.
///
/// * a Linux path (`/home/...`) is returned unchanged;
/// * a WSL UNC path becomes the Linux path inside the distro - checked BEFORE the leading-slash
///   rule: a forward-slashed UNC (`//wsl.localhost/...`) also starts with `/`;
/// * a drive path (`C:\Users\foo`) becomes `/mnt/c/Users/foo`;
/// * anything else has its back-slashes turned into forward-slashes.
///
/// A blank input is returned unchanged.
pub fn to_wsl_path(windows_path: &str) -> String {
    if windows_path.trim().is_empty() {
        return windows_path.to_owned();
    }
    if let Some(location) = parse_unc_path(windows_path) {
        return location.linux_path;
    }
    if windows_path.starts_with('/') {
        return windows_path.to_owned();
    }
    let mut chars = windows_path.chars();
    if let (Some(drive), Some(':')) = (chars.next(), chars.next()) {
        let rest = windows_path[drive.len_utf8() + 1..].replace('\\', "/");
        let with_slash = if rest.starts_with('/') {
            rest
        } else {
            format!("/{rest}")
        };
        let full = format!("/mnt/{}{with_slash}", drive.to_lowercase());
        let trimmed = full.trim_end_matches('/');
        return if trimmed.is_empty() {
            format!("/mnt/{}", drive.to_lowercase())
        } else {
            trimmed.to_owned()
        };
    }
    windows_path.replace('\\', "/")
}

/// The cwd the child will actually see, for a WSL backend (Linux, inside the distro): a WSL UNC
/// path is converted to the inner Linux path. A no-op elsewhere or for any other path.
pub fn resolve_wsl_cwd(cwd: &str) -> String {
    resolve_wsl_cwd_for(cwd, cfg!(target_os = "linux"))
}

fn resolve_wsl_cwd_for(cwd: &str, linux: bool) -> String {
    if linux && is_wsl_unc_path(cwd) {
        to_wsl_path(cwd)
    } else {
        cwd.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn location(distro: &str, path: &str) -> Option<WslLocation> {
        Some(WslLocation {
            distro: distro.into(),
            linux_path: path.into(),
        })
    }

    #[test]
    fn parses_the_distro_and_linux_path_from_both_prefixes() {
        assert_eq!(
            parse_unc_path("\\\\wsl.localhost\\Ubuntu\\home\\user\\proj"),
            location("Ubuntu", "/home/user/proj")
        );
        assert_eq!(
            parse_unc_path("\\\\wsl$\\NixOS\\home\\maicol07"),
            location("NixOS", "/home/maicol07")
        );
        assert_eq!(
            parse_unc_path("//wsl.localhost/Ubuntu/home/yhk/test-proj"),
            location("Ubuntu", "/home/yhk/test-proj")
        );
    }

    #[test]
    fn preserves_distro_casing_while_matching_the_host_case_insensitively() {
        assert_eq!(
            parse_unc_path("\\\\WSL.LOCALHOST\\Ubuntu-22.04\\srv\\app"),
            location("Ubuntu-22.04", "/srv/app")
        );
    }

    #[test]
    fn returns_the_distro_root_when_there_is_no_inner_path() {
        assert_eq!(
            parse_unc_path("\\\\wsl.localhost\\Ubuntu"),
            location("Ubuntu", "/")
        );
    }

    #[test]
    fn a_non_wsl_path_does_not_parse() {
        assert_eq!(parse_unc_path("C:\\Users\\foo"), None);
        assert_eq!(parse_unc_path("/home/user"), None);
        assert_eq!(parse_unc_path(""), None);
        assert_eq!(parse_unc_path("//wsl.localhost/"), None);
    }

    #[test]
    fn converts_a_wsl_unc_path_to_the_inner_linux_path() {
        assert_eq!(
            to_wsl_path("\\\\wsl.localhost\\Ubuntu\\home\\yhk\\test-proj"),
            "/home/yhk/test-proj"
        );
        assert_eq!(
            to_wsl_path("//wsl.localhost/Ubuntu/home/yhk/test-proj"),
            "/home/yhk/test-proj"
        );
        assert_eq!(
            to_wsl_path("\\\\wsl$\\NixOS\\home\\maicol07"),
            "/home/maicol07"
        );
    }

    #[test]
    fn converts_a_drive_path_to_a_mnt_path() {
        assert_eq!(to_wsl_path("C:\\Users\\foo\\bar"), "/mnt/c/Users/foo/bar");
        assert_eq!(to_wsl_path("D:\\work"), "/mnt/d/work");
        assert_eq!(to_wsl_path("C:\\"), "/mnt/c");
    }

    #[test]
    fn leaves_an_existing_linux_path_and_blank_input_unchanged() {
        assert_eq!(to_wsl_path("/home/user/proj"), "/home/user/proj");
        assert_eq!(to_wsl_path(""), "");
        assert_eq!(to_wsl_path("  "), "  ");
    }

    #[test]
    fn other_paths_only_get_forward_slashes() {
        assert_eq!(to_wsl_path("relative\\dir"), "relative/dir");
    }

    #[test]
    fn only_a_linux_backend_converts_the_cwd() {
        let unc = "\\\\wsl.localhost\\Ubuntu\\home\\me\\proj";
        assert_eq!(resolve_wsl_cwd_for(unc, true), "/home/me/proj");
        assert_eq!(resolve_wsl_cwd_for(unc, false), unc);
        assert_eq!(resolve_wsl_cwd_for("/home/me", true), "/home/me");
    }
}
