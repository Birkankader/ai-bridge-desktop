//! Path helpers for reasoning about working directories.
//!
//! Ports the functions of `backend/src/shared/working-dir-path.ts` that the project list and the
//! user's pins need. Working-directory paths reach us as the CLI recorded them (the `cwd` of a
//! JSONL entry), so on Windows they can arrive backslash-separated; every comparison therefore runs
//! on a normalized form rather than on the raw string.

/// `path` in its ordinary spelling, without the `\\?\` a canonicalized Windows path starts with:
/// `\\?\C:\repo` is `C:\repo` and `\\?\UNC\host\share` is `\\host\share`. The built-in agent's
/// session records hold the canonical form, and it is the one a person should never see.
pub fn plain_working_dir(path: &str) -> String {
    if let Some(share) = path.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{share}");
    }
    path.strip_prefix(r"\\?\").unwrap_or(path).to_owned()
}

/// Separator-agnostic form used for comparison only: a verbatim prefix goes, backslashes become
/// forward slashes and trailing slashes are dropped. Never render this to the user.
pub fn normalize_working_dir_path(path: &str) -> String {
    plain_working_dir(path)
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_owned()
}

/// Whether the path came from a Windows host, judged from the path itself: a drive letter or a
/// backslash does. The machine we run on says nothing about the paths we compare.
fn is_windows_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    drive || path.contains('\\')
}

/// Comparison keys for a pair of paths: normalized, and case-folded when either side looks like
/// Windows (its file systems are case-insensitive). Posix paths stay cased. The decision is made
/// for the pair, because the same directory can reach us spelled `C:\repo` from one source and
/// `C:/repo` from another.
fn comparison_keys(a: &str, b: &str) -> (String, String) {
    let (na, nb) = (normalize_working_dir_path(a), normalize_working_dir_path(b));
    if is_windows_path(a) || is_windows_path(b) {
        (na.to_lowercase(), nb.to_lowercase())
    } else {
        (na, nb)
    }
}

/// True when `a` and `b` name the same directory, separators aside.
pub fn is_same_working_dir(a: &str, b: &str) -> bool {
    let (ka, kb) = comparison_keys(a, b);
    ka == kb
}

/// Path segments of `path`, separators aside. Empty segments are dropped.
pub fn working_dir_segments(path: &str) -> Vec<String> {
    normalize_working_dir_path(path)
        .split('/')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Last segment of `path` - the folder's own name - or `path` if it has none.
pub fn working_dir_name(path: &str) -> String {
    working_dir_segments(path)
        .pop()
        .unwrap_or_else(|| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separators_and_trailing_slashes_do_not_matter() {
        assert!(is_same_working_dir("/a/b", "/a/b/"));
        assert!(is_same_working_dir("C:\\repo\\app", "C:/repo/app"));
        assert!(is_same_working_dir("C:\\repo\\app\\", "C:/repo/app"));
    }

    #[test]
    fn a_verbatim_path_is_the_same_directory_as_its_ordinary_spelling() {
        assert!(is_same_working_dir(r"\\?\C:\repo\app", r"C:\repo\app"));
        assert!(is_same_working_dir(r"\\?\C:\Repo\App", "c:/repo/app/"));
        assert!(is_same_working_dir(
            r"\\?\UNC\host\share\app",
            r"\\host\share\app"
        ));
        assert!(!is_same_working_dir(r"\\?\C:\repo\app", r"C:\repo\other"));
        assert_eq!(working_dir_name(r"\\?\C:\repo\app"), "app");
    }

    #[test]
    fn the_plain_spelling_only_takes_the_verbatim_prefix_off() {
        assert_eq!(plain_working_dir(r"\\?\C:\repo\app"), r"C:\repo\app");
        assert_eq!(
            plain_working_dir(r"\\?\UNC\host\share\app"),
            r"\\host\share\app"
        );
        assert_eq!(plain_working_dir(r"C:\repo\app"), r"C:\repo\app");
        assert_eq!(plain_working_dir(r"\\host\share"), r"\\host\share");
        assert_eq!(plain_working_dir("/home/me/app"), "/home/me/app");
    }

    #[test]
    fn windows_paths_compare_case_insensitively_and_posix_paths_do_not() {
        assert!(is_same_working_dir("C:\\Repo", "c:\\repo"));
        assert!(is_same_working_dir("C:/Repo", "c:\\REPO"));
        assert!(!is_same_working_dir("/Users/Me/App", "/users/me/app"));
    }

    #[test]
    fn the_name_is_the_last_segment() {
        assert_eq!(working_dir_name("/home/user/deep-project"), "deep-project");
        assert_eq!(working_dir_name("C:\\Users\\me\\my-app"), "my-app");
        assert_eq!(working_dir_name("D:\\work\\proj\\"), "proj");
        assert_eq!(working_dir_name("/"), "/");
        assert_eq!(working_dir_name(""), "");
    }

    #[test]
    fn segments_drop_empty_parts() {
        assert_eq!(working_dir_segments("//a//b/"), vec!["a", "b"]);
    }
}
