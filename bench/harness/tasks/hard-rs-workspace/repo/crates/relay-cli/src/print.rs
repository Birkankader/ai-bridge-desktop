//! `--print-config` (see README.md).

use std::fmt::Write;

use relay_config::{Config, Origin, SETTINGS};

/// Every setting of `config` in the config file format, each with where its value came from.
pub fn render(config: &Config) -> String {
    let mut out = String::new();
    let mut section = "";
    for setting in SETTINGS {
        if setting.section != section {
            if !section.is_empty() {
                out.push('\n');
            }
            section = setting.section;
            let _ = writeln!(out, "[{section}]");
        }
        let name = setting.name();
        let value = config.get(&name).unwrap_or_else(|| panic!("{name} has no value"));
        let origin = match config.origin(&name) {
            Origin::Default => "default".to_string(),
            Origin::File { line } => format!("line {line}"),
            Origin::Flag(flag) => flag,
        };
        let _ = writeln!(out, "{} = {value}  # {origin}", setting.key);
    }
    out
}
