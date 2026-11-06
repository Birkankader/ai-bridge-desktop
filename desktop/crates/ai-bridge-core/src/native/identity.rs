//! The looks an agent or a team can have: one of eight colours and one of a fixed set of icons.
//!
//! The single source of both lists is `webview/src/shared/identity.ts`; this is the core's copy, and
//! a test below reads that file and fails when the two differ. A value the app does not know is
//! never an error in a file the user wrote: it is read as "none" and the default is drawn. Only the
//! app's own editors refuse one, because they offer nothing else. Looks grant nothing.

/// Claude Code's agent colour names, in the order the TypeScript list has them.
pub const COLORS: &[&str] = &[
    "red", "orange", "yellow", "green", "cyan", "blue", "purple", "pink",
];

/// The icon ids, in the order the TypeScript list has them.
pub const ICONS: &[&str] = &[
    "map",
    "globe",
    "database",
    "chart",
    "beaker",
    "bug",
    "shield",
    "code",
    "terminal",
    "document",
    "book",
    "cube",
    "server",
    "cloud",
    "eye",
    "pencil",
    "puzzle",
    "rocket",
    "light-bulb",
    "academic-cap",
    "camera",
    "wrench",
    "sparkles",
    "users",
];

/// A colour the app knows, or `None`. Case and surrounding quotes are not part of a name.
pub fn color(value: &str) -> Option<&'static str> {
    known(COLORS, value)
}

/// An icon the app knows, or `None`.
pub fn icon(value: &str) -> Option<&'static str> {
    known(ICONS, value)
}

fn known(list: &[&'static str], value: &str) -> Option<&'static str> {
    let value = value.trim().trim_matches(['"', '\'']).trim();
    list.iter()
        .copied()
        .find(|known| known.eq_ignore_ascii_case(value))
}

/// The value an editor sent for `key`: absent or null is none, a known name is itself, anything else
/// is refused. The editor offers only the listed names, so another one is a mistake, not a choice.
pub fn requested(
    value: Option<&serde_json::Value>,
    key: &str,
) -> Result<Option<&'static str>, String> {
    let (list, what) = match key {
        "color" => (COLORS, "colour"),
        _ => (ICONS, "icon"),
    };
    match value {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(text)) => list
            .iter()
            .copied()
            .find(|known| *known == text)
            .map(Some)
            .ok_or_else(|| format!("\"{text}\" is not one of the app's {what}s.")),
        Some(_) => Err(format!("The {what} must be a name.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The quoted names of `export const <name> = [ ... ]` in the TypeScript file, in order.
    fn listed(text: &str, name: &str) -> Vec<String> {
        let start = text
            .find(&format!("export const {name} = ["))
            .unwrap_or_else(|| panic!("{name} is not in identity.ts"));
        let rest = &text[start..];
        let open = rest.find('[').unwrap();
        let close = rest.find(']').unwrap();
        rest[open + 1..close]
            .split(',')
            .map(|item| item.trim().trim_matches(['\'', '"']).to_owned())
            .filter(|item| !item.is_empty())
            .collect()
    }

    #[test]
    fn the_lists_are_the_ones_in_the_webview_file() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let text = std::fs::read_to_string(root.join("webview/src/shared/identity.ts"))
            .expect("webview/src/shared/identity.ts");
        assert_eq!(listed(&text, "IDENTITY_COLORS"), COLORS);
        assert_eq!(listed(&text, "IDENTITY_ICONS"), ICONS);
    }

    #[test]
    fn a_name_is_known_in_any_case_and_anything_else_is_none() {
        assert_eq!(color("Blue"), Some("blue"));
        assert_eq!(color(" 'pink' "), Some("pink"));
        assert_eq!(color("magenta"), None);
        assert_eq!(icon("light-bulb"), Some("light-bulb"));
        assert_eq!(icon("#ff0000"), None);
        assert_eq!(icon(""), None);
    }

    #[test]
    fn an_editor_may_send_only_a_listed_name() {
        use serde_json::json;
        assert_eq!(requested(None, "color"), Ok(None));
        assert_eq!(requested(Some(&json!(null)), "icon"), Ok(None));
        assert_eq!(requested(Some(&json!("green")), "color"), Ok(Some("green")));
        assert!(requested(Some(&json!("Green")), "color").is_err());
        assert!(requested(Some(&json!("magenta")), "color").is_err());
        assert!(requested(Some(&json!(3)), "icon").is_err());
    }
}
