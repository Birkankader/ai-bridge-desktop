//! A release's changelog as a Confluence page: headings and lists in the storage format, built from
//! the entries the user approved.

use serde_json::Value;

/// The kinds of an entry, in the order the page lists them.
pub const KINDS: [&str; 4] = ["feature", "improvement", "fix", "other"];

/// The languages a changelog can be written in, by the name the model is told.
pub const LANGUAGES: [&str; 2] = ["Turkish", "English"];

fn heading(kind: &str, language: &str) -> &'static str {
    match (kind, language == "English") {
        ("feature", true) => "New",
        ("feature", false) => "Yeni",
        ("improvement", true) => "Improvements",
        ("improvement", false) => "İyileştirmeler",
        ("fix", true) => "Fixes",
        ("fix", false) => "Düzeltmeler",
        (_, true) => "Other",
        (_, false) => "Diğer",
    }
}

/// Text as XML holds it. A control character XML 1.0 has no place for is left out: Confluence would
/// refuse the whole page for it.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("<br/>"),
            '\t' => out.push(' '),
            c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

/// An entry's text: `code` between backticks is code, everything else is as typed.
fn line(text: &str) -> String {
    let parts: Vec<&str> = text.trim().split('`').collect();
    // An odd backtick pairs with nothing: then all of them are only characters.
    if parts.len().is_multiple_of(2) {
        return escaped(text.trim());
    }
    parts
        .iter()
        .enumerate()
        .map(|(at, part)| match at % 2 {
            1 if !part.is_empty() => format!("<code>{}</code>", escaped(part)),
            _ => escaped(part),
        })
        .collect()
}

/// The page's body. `entries` are the approved ones, each with `kind`, `text` and `issues`;
/// `jira` is the address of the Jira server the issues are linked to, when one is connected.
pub fn body(entries: &[Value], language: &str, jira: Option<&str>) -> String {
    let mut out = String::new();
    for kind in KINDS {
        let mut items = String::new();
        for entry in entries.iter().filter(|entry| kind_of(entry) == kind) {
            let issues: Vec<String> = entry["issues"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|key| match jira {
                    Some(jira) => format!(
                        "<a href=\"{}/browse/{}\">{}</a>",
                        escaped(jira),
                        escaped(key),
                        escaped(key)
                    ),
                    None => escaped(key),
                })
                .collect();
            items.push_str("<li>");
            items.push_str(&line(entry["text"].as_str().unwrap_or_default()));
            if !issues.is_empty() {
                items.push_str(&format!(" ({})", issues.join(", ")));
            }
            items.push_str("</li>");
        }
        if !items.is_empty() {
            out.push_str(&format!(
                "<h2>{}</h2><ul>{items}</ul>",
                heading(kind, language)
            ));
        }
    }
    out
}

/// The entry's kind; one this version does not know is `other`.
pub fn kind_of(entry: &Value) -> &'static str {
    let kind = entry["kind"].as_str().unwrap_or_default();
    KINDS
        .into_iter()
        .find(|each| *each == kind)
        .unwrap_or("other")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_page_groups_the_entries_and_escapes_what_people_typed() {
        let entries = [
            json!({"kind":"fix","text":"Ara & bul <hızlı>","issues":["PRJ-1","PRJ-2"]}),
            json!({"kind":"feature","text":"`aib run` geldi\nkonsoldan"}),
            json!({"kind":"unknown","text":"tek ` işaret\u{7}"}),
        ];
        assert_eq!(
            body(&entries, "Turkish", Some("https://jira.example.com")),
            "<h2>Yeni</h2><ul><li><code>aib run</code> geldi<br/>konsoldan</li></ul>\
             <h2>Düzeltmeler</h2><ul><li>Ara &amp; bul &lt;hızlı&gt; \
             (<a href=\"https://jira.example.com/browse/PRJ-1\">PRJ-1</a>, \
             <a href=\"https://jira.example.com/browse/PRJ-2\">PRJ-2</a>)</li></ul>\
             <h2>Diğer</h2><ul><li>tek ` işaret</li></ul>"
        );
        let english = body(&entries[..1], "English", None);
        assert!(english.starts_with("<h2>Fixes</h2>") && english.contains("(PRJ-1, PRJ-2)"));
    }
}
