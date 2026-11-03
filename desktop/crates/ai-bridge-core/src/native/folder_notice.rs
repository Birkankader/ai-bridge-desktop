//! The first built-in turn in a folder whose rule files reach the prompt says so, once. A cloned
//! repository's `AGENTS.md` and `CLAUDE.md` are loaded from the first message; the user should be able
//! to see that and read them. Nothing here changes what is loaded, and nothing blocks: the prompt keeps
//! labelling them as data.
//!
//! `native-seen-folders.json` holds the folders that have shown the notice. A folder without a rule file
//! stays out of it, so a `git pull` that brings the first one still tells the user.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const FILE: &str = "native-seen-folders.json";
/// Two turns in this process must not both read the old list and lose one folder's entry. Another
/// process doing the same costs one notice shown twice.
static GATE: Mutex<()> = Mutex::new(());

fn key(root: &Path) -> String {
    let text = root.to_string_lossy();
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.into_owned()
    }
}

fn read(path: &Path) -> Option<Vec<String>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    };
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    value["folders"]
        .as_array()?
        .iter()
        .map(|folder| folder.as_str().map(str::to_owned))
        .collect()
}

fn write(path: &Path, folders: &[String]) -> std::io::Result<()> {
    let temporary = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let text = json!({"version":1,"folders":folders}).to_string();
    std::fs::write(&temporary, text)
        .and_then(|()| std::fs::rename(&temporary, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&temporary);
        })
}

/// The rule files to name for a folder of `roots` that has not shown its notice yet, and records that
/// it now has. A list that cannot be read shows no notice and stays as it is: this is information, and
/// a broken file must neither say it on every turn nor lose what the file held.
pub(super) fn first_time(data_dir: &Path, roots: &[PathBuf], rules: &[Value]) -> Vec<String> {
    let in_root = |root: &Path, row: &Value| {
        row["path"]
            .as_str()
            .is_some_and(|path| Path::new(path).parent() == Some(root))
    };
    if !roots
        .iter()
        .any(|root| rules.iter().any(|row| in_root(root, row)))
    {
        return Vec::new();
    }
    let path = data_dir.join(FILE);
    let _gate = GATE.lock().unwrap_or_else(|p| p.into_inner());
    let Some(mut seen) = read(&path) else {
        tracing::warn!("the list of folders that showed their rule notice cannot be read");
        return Vec::new();
    };
    let mut files = Vec::new();
    for root in roots {
        let rows: Vec<_> = rules.iter().filter(|row| in_root(root, row)).collect();
        if rows.is_empty() || seen.contains(&key(root)) {
            continue;
        }
        seen.push(key(root));
        files.extend(
            rows.iter()
                .filter_map(|row| row["path"].as_str().map(str::to_owned)),
        );
    }
    if files.is_empty() {
        return files;
    }
    if let Err(error) = std::fs::create_dir_all(data_dir).and_then(|()| write(&path, &seen)) {
        // The notice still goes out; it may be said again at the next turn.
        tracing::warn!(%error, "the folders that showed their rule notice could not be saved");
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(root: &Path, name: &str) -> Value {
        json!({"path":root.join(name).display().to_string(),"bytes":3,"truncated":false})
    }

    #[test]
    fn a_folder_says_it_once_and_only_when_it_has_a_rule_file() {
        let data = tempfile::tempdir().unwrap();
        let root = PathBuf::from(if cfg!(windows) {
            r"C:\work\one"
        } else {
            "/work/one"
        });
        let roots = [root.clone()];
        assert!(first_time(data.path(), &roots, &[]).is_empty());
        assert!(!data.path().join(FILE).exists());
        let rules = [rule(&root, "AGENTS.md"), rule(&root, "CLAUDE.md")];
        assert_eq!(
            first_time(data.path(), &roots, &rules),
            [
                root.join("AGENTS.md").display().to_string(),
                root.join("CLAUDE.md").display().to_string()
            ]
        );
        assert!(first_time(data.path(), &roots, &rules).is_empty());
    }

    #[test]
    fn nested_rule_files_and_other_folders_do_not_count() {
        let data = tempfile::tempdir().unwrap();
        let root = PathBuf::from(if cfg!(windows) {
            r"C:\work\one"
        } else {
            "/work/one"
        });
        let nested = rule(&root.join("package"), "AGENTS.md");
        assert!(first_time(data.path(), &[root.clone()], &[nested.clone()]).is_empty());
        let linked = PathBuf::from(if cfg!(windows) {
            r"C:\work\two"
        } else {
            "/work/two"
        });
        let roots = [root.clone(), linked.clone()];
        let rules = [rule(&root, "AGENTS.md"), nested];
        assert_eq!(first_time(data.path(), &roots, &rules).len(), 1);
        // A linked folder that gets its first rule file later is new at that moment.
        let rules = [rule(&root, "AGENTS.md"), rule(&linked, "CLAUDE.md")];
        assert_eq!(
            first_time(data.path(), &roots, &rules),
            [linked.join("CLAUDE.md").display().to_string()]
        );
    }

    #[test]
    fn a_broken_list_shows_nothing_and_is_left_as_it_is() {
        let data = tempfile::tempdir().unwrap();
        std::fs::write(data.path().join(FILE), "{broken").unwrap();
        let root = PathBuf::from(if cfg!(windows) {
            r"C:\work\one"
        } else {
            "/work/one"
        });
        assert!(first_time(data.path(), &[root.clone()], &[rule(&root, "AGENTS.md")]).is_empty());
        assert_eq!(
            std::fs::read_to_string(data.path().join(FILE)).unwrap(),
            "{broken"
        );
    }
}
