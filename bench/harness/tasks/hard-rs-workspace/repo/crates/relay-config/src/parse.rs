//! Reading a config file (the format is in the crate's README).

use std::collections::HashMap;

use crate::error::{ConfigError, ErrorKind};
use crate::schema::{self, SETTINGS};
use crate::{Config, Origin};

/// Reads a config file. Settings it does not set keep their defaults.
pub fn parse(text: &str) -> Result<Config, ConfigError> {
    let mut config = Config::default();
    let mut section: Option<&str> = None;
    // The line each setting was set on.
    let mut seen: HashMap<String, usize> = HashMap::new();

    for (index, raw) in text.lines().enumerate() {
        let line = index + 1;
        let fail = |kind| ConfigError { line, kind };
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix('[') {
            let name = rest.strip_suffix(']').ok_or_else(|| fail(ErrorKind::Syntax))?.trim();
            if !SETTINGS.iter().any(|setting| setting.section == name) {
                return Err(fail(ErrorKind::UnknownSection(name.to_string())));
            }
            section = Some(name);
            continue;
        }

        let (key, value) = trimmed.split_once('=').ok_or_else(|| fail(ErrorKind::Syntax))?;
        let (key, value) = (key.trim(), value.trim());
        if key.is_empty() {
            return Err(fail(ErrorKind::Syntax));
        }
        let Some(section) = section else {
            return Err(fail(ErrorKind::OutsideSection(key.to_string())));
        };
        let setting = schema::find(&format!("{section}.{key}")).ok_or_else(|| {
            fail(ErrorKind::UnknownKey { section: section.to_string(), key: key.to_string() })
        })?;
        let name = setting.name();
        if let Some(&first_line) = seen.get(&name) {
            return Err(fail(ErrorKind::Duplicate { key: key.to_string(), first_line }));
        }
        let value = setting
            .read(value)
            .map_err(|problem| fail(ErrorKind::Invalid { key: key.to_string(), problem }))?;
        config.store(setting, value, Origin::File { line });
        seen.insert(name, line);
    }
    Ok(config)
}
