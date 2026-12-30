//! The language of what the app has written without being asked for each time: the summaries and
//! reply drafts of the Mail page and the notes the built-in agent's memory learns by itself. The
//! global setting `autoTextLanguage`, Turkish unless the user chose English. It follows neither the interface
//! (`uiLanguage`) nor the language the agent answers in.

use serde_json::{Map, Value};
use std::path::Path;

/// The setting's key and the values it takes.
pub const KEY: &str = "autoTextLanguage";
pub const VALUES: [&str; 2] = ["turkish", "english"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextLanguage {
    #[default]
    Turkish,
    English,
}

impl TextLanguage {
    /// What the app's global settings say; Turkish for an absent or unknown value.
    pub fn of(settings: &Map<String, Value>) -> Self {
        match settings.get(KEY).and_then(Value::as_str) {
            Some("english") => Self::English,
            _ => Self::Turkish,
        }
    }

    /// The same, read from the global settings file in `data_dir`. A file that is not there or
    /// cannot be read says nothing, so it is Turkish.
    pub fn read(data_dir: &Path) -> Self {
        std::fs::read(data_dir.join("settings.js"))
            .ok()
            .and_then(|bytes| {
                super::app::parse_settings_source(&String::from_utf8_lossy(&bytes)).ok()
            })
            .map(|settings| Self::of(&settings))
            .unwrap_or_default()
    }

    /// Its name as a request to a model says it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Turkish => "Turkish",
            Self::English => "English",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_turkish_until_the_user_chooses_english_whatever_the_interface_is() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(TextLanguage::read(dir.path()), TextLanguage::Turkish);
        for (file, language) in [
            (r#"{"uiLanguage": "english"}"#, TextLanguage::Turkish),
            (r#"{"autoTextLanguage": "turkish"}"#, TextLanguage::Turkish),
            (r#"{"autoTextLanguage": "klingon"}"#, TextLanguage::Turkish),
            ("not settings", TextLanguage::Turkish),
            (
                "{\n  // a comment\n  \"uiLanguage\": \"turkish\",\n  \"autoTextLanguage\": \"english\"\n}",
                TextLanguage::English,
            ),
        ] {
            std::fs::write(dir.path().join("settings.js"), file).unwrap();
            assert_eq!(TextLanguage::read(dir.path()), language, "{file}");
        }
    }
}
