//! WSL locations on a Windows host.
//!
//! Ports `isWslUncPath` of `backend/src/core/wsl-path.ts`. A project that lives inside WSL reaches
//! a Windows program as a UNC path (`\\wsl.localhost\Ubuntu\home\me\proj`, or the legacy
//! `\\wsl$\Ubuntu\...`). The session list and the CLI driver both need to recognise one: the
//! sessions of such a project are named after the Linux path the in-distro CLI saw, so a lookup by
//! the UNC path always misses.

/// True when `path` is a WSL UNC path, in either slash style and any case.
pub fn is_wsl_unc_path(path: &str) -> bool {
    let normalized = path.replace('\\', "/").to_lowercase();
    normalized.starts_with("//wsl.localhost/") || normalized.starts_with("//wsl$/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_unc_forms_in_both_slash_styles_are_wsl_paths() {
        assert!(is_wsl_unc_path("\\\\wsl.localhost\\Ubuntu\\home\\me\\proj"));
        assert!(is_wsl_unc_path("//wsl.localhost/Ubuntu/home/me/proj"));
        assert!(is_wsl_unc_path("\\\\wsl$\\NixOS\\home\\me"));
        assert!(is_wsl_unc_path("//WSL.LocalHost/Ubuntu"));
    }

    #[test]
    fn ordinary_paths_are_not() {
        assert!(!is_wsl_unc_path(""));
        assert!(!is_wsl_unc_path("C:\\Users\\me\\proj"));
        assert!(!is_wsl_unc_path("/home/me/proj"));
        assert!(!is_wsl_unc_path("\\\\server\\share\\wsl.localhost\\x"));
    }
}
