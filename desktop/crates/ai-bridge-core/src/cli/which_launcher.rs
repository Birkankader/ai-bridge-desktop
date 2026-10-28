//! Pick the launcher `cmd.exe` would actually execute from a list of `where` matches.
//!
//! Ports `backend/src/core/which-launcher.ts` and its tests.
//!
//! `where claude` lists every match in PATH order, INCLUDING the extension-less shell script (the
//! MSYS/bash wrapper npm ships next to `claude.cmd`). `cmd.exe` never runs that extension-less
//! file: it resolves a bare `claude` through PATHEXT (`.COM;.EXE;.BAT;.CMD;...`). Taking the first
//! line points at a file that is NOT what runs, and desyncs everything derived from it
//! (install-method detection, the update target) from the binary actually spawned. Choosing the
//! first line whose extension is in PATHEXT restores that agreement.
//!
//! The lines are in PATH-directory order, so the first PATHEXT match corresponds to the directory
//! `cmd.exe` reaches first. The one unmodelled case is several executable extensions for `claude`
//! inside a single directory, which does not occur for the launchers we drive.

/// PATHEXT when the environment has none (Windows' own default order).
pub const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";

/// The first line of `where_stdout` whose extension is in `pathext`, else the first line; `None`
/// for empty output.
pub fn pick_win32_launcher(where_stdout: &str, pathext: &str) -> Option<String> {
    let lines: Vec<&str> = where_stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let first = *lines.first()?;

    let extensions: Vec<String> = pathext
        .split(';')
        .map(|e| e.trim().to_lowercase())
        .filter(|e| !e.is_empty())
        .collect();

    let with_extension = lines.iter().find(|line| {
        line.rfind('.')
            .map(|dot| extensions.contains(&line[dot..].to_lowercase()))
            .unwrap_or(false)
    });
    Some((*with_extension.unwrap_or(&first)).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    // A representative PATHEXT (Windows default order).
    const PATHEXT: &str = ".COM;.EXE;.BAT;.CMD;.VBS;.VBE;.JS;.JSE;.WSF;.WSH;.MSC";

    #[test]
    fn skips_the_extension_less_script_and_picks_the_pathext_match_in_the_same_dir() {
        // `where claude` lists the MSYS/bash script (no extension) BEFORE the .cmd.
        let out = [
            "C:\\Users\\me\\AppData\\Roaming\\npm\\claude",
            "C:\\Users\\me\\AppData\\Roaming\\npm\\claude.cmd",
        ]
        .join("\r\n");
        assert_eq!(
            pick_win32_launcher(&out, PATHEXT).as_deref(),
            Some("C:\\Users\\me\\AppData\\Roaming\\npm\\claude.cmd")
        );
    }

    #[test]
    fn respects_path_order_across_directories_the_first_executable_wins() {
        // Two installs (npm then pnpm). npm's dir comes first in PATH, so its .cmd is what
        // cmd.exe actually runs; the pnpm launcher must not be chosen.
        let out = [
            "C:\\Users\\me\\AppData\\Roaming\\npm\\claude",
            "C:\\Users\\me\\AppData\\Roaming\\npm\\claude.cmd",
            "C:\\Users\\me\\AppData\\Local\\pnpm\\claude",
            "C:\\Users\\me\\AppData\\Local\\pnpm\\claude.CMD",
        ]
        .join("\r\n");
        assert_eq!(
            pick_win32_launcher(&out, PATHEXT).as_deref(),
            Some("C:\\Users\\me\\AppData\\Roaming\\npm\\claude.cmd")
        );
    }

    #[test]
    fn matches_the_extension_case_insensitively() {
        assert_eq!(
            pick_win32_launcher("C:\\tools\\claude.CMD", PATHEXT).as_deref(),
            Some("C:\\tools\\claude.CMD")
        );
    }

    #[test]
    fn falls_back_to_the_first_line_when_no_line_matches_pathext() {
        let out = ["C:\\weird\\claude", "C:\\weird\\claude.foo"].join("\r\n");
        assert_eq!(
            pick_win32_launcher(&out, PATHEXT).as_deref(),
            Some("C:\\weird\\claude")
        );
    }

    #[test]
    fn ignores_blank_lines_and_surrounding_whitespace() {
        let out = ["", "  C:\\p\\claude  ", "C:\\p\\claude.cmd", ""].join("\r\n");
        assert_eq!(
            pick_win32_launcher(&out, PATHEXT).as_deref(),
            Some("C:\\p\\claude.cmd")
        );
    }

    #[test]
    fn returns_none_for_empty_or_whitespace_only_output() {
        assert_eq!(pick_win32_launcher("", PATHEXT), None);
        assert_eq!(pick_win32_launcher("   \r\n  ", PATHEXT), None);
    }
}
