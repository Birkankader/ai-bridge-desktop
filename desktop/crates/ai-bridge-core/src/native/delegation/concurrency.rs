//! How many children of one root run work at the same time: a global setting, 1 to 8, three by
//! default. A run reads it once, when its first child is accepted, records it on its group as
//! `maxConcurrentChildren` and keeps it to the end; the other children wait in the queue. The
//! global limit of the task queue is for the turns of chats and does not bound children.

use serde_json::Value;
use std::path::Path;

/// The key in the global `settings.js`.
pub const SETTING: &str = "nativeChildConcurrency";
pub const DEFAULT: u32 = 3;
pub const MIN: u32 = 1;
pub const MAX: u32 = 8;

/// Whether a recorded or stored value is one this build runs with.
pub fn valid(value: u64) -> bool {
    (u64::from(MIN)..=u64::from(MAX)).contains(&value)
}

/// The setting, from the text of the user's global settings file. A missing file or key, a file
/// that cannot be parsed and a value that is not a whole number from 1 to 8 all mean the default.
pub fn from_source(settings_source: Option<&str>) -> u32 {
    settings_source
        .and_then(|source| crate::settings::app::parse_settings_source(source).ok())
        .and_then(|settings| settings.get(SETTING).and_then(Value::as_u64))
        .filter(|value| valid(*value))
        .map_or(DEFAULT, |value| value as u32)
}

/// The same, read from the app's own data directory. Never from a project.
pub fn read(data_dir: &Path) -> u32 {
    let source = std::fs::read(data_dir.join("settings.js"))
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    from_source(source.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_is_read_from_the_global_file_and_anything_else_means_three() {
        assert_eq!(from_source(None), DEFAULT);
        assert_eq!(from_source(Some("{ not json")), DEFAULT);
        assert_eq!(from_source(Some(r#"{"theme":"dark"}"#)), DEFAULT);
        assert_eq!(from_source(Some(r#"{"nativeChildConcurrency":5}"#)), 5);
        assert_eq!(from_source(Some(r#"{"nativeChildConcurrency":1}"#)), 1);
        assert_eq!(from_source(Some(r#"{"nativeChildConcurrency":8}"#)), 8);
        for value in ["0", "9", "2.5", "-1", r#""4""#, "null", "true"] {
            let source = format!(r#"{{"nativeChildConcurrency":{value}}}"#);
            assert_eq!(from_source(Some(&source)), DEFAULT, "{value}");
        }
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()), DEFAULT);
        std::fs::write(
            dir.path().join("settings.js"),
            r#"{"nativeChildConcurrency":6}"#,
        )
        .unwrap();
        assert_eq!(read(dir.path()), 6);
    }
}
