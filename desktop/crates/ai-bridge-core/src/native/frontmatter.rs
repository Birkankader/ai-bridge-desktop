//! Rewriting the frontmatter of a file the user owns (an agent file, a skill's `SKILL.md`) the way a
//! person would edit it: only the keys the app's editor owns change, and every other line, comment
//! and blank line stays where it was, with the file's own line endings. The loaders stay the judges
//! of what a file means; the editors run them on the exact bytes they are about to write.

/// A file split at its frontmatter fences, each piece with its own line end.
pub(crate) struct Parts<'a> {
    pub bom: &'a str,
    pub open: &'a str,
    pub lines: Vec<&'a str>,
    pub close: &'a str,
    pub body: &'a str,
}

/// The pieces of a file that opens with `---` and closes it again, found the way the loaders find
/// them; `None` for any other file.
pub(crate) fn split(text: &str) -> Option<Parts<'_>> {
    let (bom, rest) = match text.strip_prefix('\u{feff}') {
        Some(rest) => ("\u{feff}", rest),
        None => ("", text),
    };
    let mut pieces = rest.split_inclusive('\n');
    let open = pieces.next()?;
    if open.trim_end() != "---" {
        return None;
    }
    let mut offset = open.len();
    let mut lines = Vec::new();
    for line in pieces {
        if line.trim_end() == "---" {
            return Some(Parts {
                bom,
                open,
                lines,
                close: line,
                body: &rest[offset + line.len()..],
            });
        }
        offset += line.len();
        lines.push(line);
    }
    None
}

/// The line end a file uses, read from its first line; a new file uses `\n`.
pub(crate) fn eol(text: &str) -> &'static str {
    match text.split_inclusive('\n').next() {
        Some(line) if line.ends_with("\r\n") => "\r\n",
        _ => "\n",
    }
}

/// What a save does to one owned key.
pub(crate) enum Edit {
    /// The value did not change: its lines stay exactly as they are.
    Keep,
    /// The key goes, with the lines that belong to it.
    Remove,
    /// These lines (without line ends) replace the key's first occurrence, or are added at the end of
    /// the frontmatter when the key is not there.
    Set(Vec<String>),
}

fn content(line: &str) -> &str {
    line.trim_end_matches(['\n', '\r'])
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

/// The frontmatter of `parts` (from the byte order mark to the closing fence) with `edits` applied.
/// A key that changes takes the lines that belong to it along: those indented below it, and the `- `
/// items of a list under a key with no value. `top_level` counts only keys that are not indented, as
/// the skill loader does; the agent loader reads a key at any indent, and so does its editor.
pub(crate) fn rewrite(
    parts: &Parts<'_>,
    edits: &[(&str, Edit)],
    eol: &str,
    top_level: bool,
) -> String {
    let mut out = String::new();
    out.push_str(parts.bom);
    out.push_str(parts.open);
    let mut written = vec![false; edits.len()];
    let mut set = |out: &mut String, at: usize| {
        if let (Edit::Set(lines), false) = (&edits[at].1, written[at]) {
            for line in lines {
                out.push_str(line);
                out.push_str(eol);
            }
            written[at] = true;
        }
    };
    let mut index = 0;
    while index < parts.lines.len() {
        let line = parts.lines[index];
        let text = content(line);
        let owned = text.split_once(':').and_then(|(key, value)| {
            if top_level && key.starts_with(char::is_whitespace) {
                return None;
            }
            let key = key.trim().to_ascii_lowercase();
            edits
                .iter()
                .position(|(owned, edit)| *owned == key && !matches!(edit, Edit::Keep))
                .map(|at| (at, value.trim().is_empty()))
        });
        let Some((at, listing)) = owned else {
            out.push_str(line);
            index += 1;
            continue;
        };
        let base = indent(text);
        let mut end = index + 1;
        let mut next = index + 1;
        while next < parts.lines.len() {
            let following = content(parts.lines[next]);
            if following.trim().is_empty() {
                next += 1;
                continue;
            }
            let belongs = indent(following) > base
                || (listing
                    && indent(following) == base
                    && following.trim_start().starts_with('-'));
            if !belongs {
                break;
            }
            next += 1;
            end = next;
        }
        set(&mut out, at);
        index = end;
    }
    for at in 0..edits.len() {
        set(&mut out, at);
    }
    out.push_str(parts.close);
    if !parts.close.ends_with('\n') {
        out.push_str(eol);
    }
    out
}

/// A whole new file: the keys that are set, in order, then the body.
pub(crate) fn new_file(edits: &[(&str, Edit)], body: &str, eol: &str) -> String {
    let mut out = format!("---{eol}");
    for (_, edit) in edits {
        if let Edit::Set(lines) = edit {
            for line in lines {
                out.push_str(line);
                out.push_str(eol);
            }
        }
    }
    out.push_str("---");
    out.push_str(eol);
    out.push_str(&body_text(body, eol));
    out
}

/// The body after the closing fence: a blank line, the text, a final line end.
pub(crate) fn body_text(body: &str, eol: &str) -> String {
    format!("{eol}{}{eol}", body.replace('\n', eol))
}

/// Text from an editor with `\n` line ends and no space around it, as the loaders compare it.
pub(crate) fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_owned()
}

/// Whether plain YAML would read `value` as something else than this text: Claude Code reads these
/// files as YAML, where `: ` ends a key, `#` starts a comment, a leading indicator starts another
/// kind of value, and `true`, `null` or a number are not text.
fn needs_quotes(value: &str) -> bool {
    let Some(first) = value.chars().next() else {
        return true;
    };
    "-?:,[]{}#&*!|>'\"%@`".contains(first)
        || first.is_ascii_digit()
        || matches!(first, '+' | '.' | '~')
        || value.contains(": ")
        || value.contains(" #")
        || value.contains('\t')
        || value.ends_with(':')
        || value != value.trim()
        || matches!(
            value.to_ascii_lowercase().as_str(),
            "true" | "false" | "yes" | "no" | "on" | "off" | "null" | "y" | "n"
        )
}

/// `value` as one YAML scalar that both YAML and the app's own loaders read back as exactly this
/// text: plain when it can be, else quoted. `None` when no quoting does both (the loaders strip a
/// quote at either end and read no escapes).
pub(crate) fn scalar(value: &str) -> Option<String> {
    if !needs_quotes(value) {
        Some(value.to_owned())
    } else if !value.contains('\'') {
        Some(format!("'{value}'"))
    } else if !value.contains('"') && !value.contains('\\') {
        Some(format!("\"{value}\""))
    } else {
        None
    }
}

/// An editor's refusal that one field caused starts with `[field <name>] `, then the sentence; any
/// other refusal is the sentence alone. The webview reads the prefix with `parseFieldError`
/// (`webview/src/shared/native-user-content.ts`) to show it under that field.
pub(crate) fn field_error(field: &str, message: impl std::fmt::Display) -> String {
    format!("[field {field}] {message}")
}

/// The text of a one-line value an editor sent: present, one line, within `max` characters, and
/// readable back by loaders that strip quotes at either end.
pub(crate) fn line_value(field: &str, value: &str, max: usize) -> Result<String, String> {
    let value = value.trim();
    if value.chars().any(char::is_control) {
        return Err(field_error(
            field,
            "It must be one line, without control characters.",
        ));
    }
    if value.chars().count() > max {
        return Err(field_error(
            field,
            format!("It can be at most {max} characters."),
        ));
    }
    if value.starts_with(['"', '\'']) || value.ends_with(['"', '\'']) {
        return Err(field_error(
            field,
            "It cannot start or end with a quote character.",
        ));
    }
    Ok(value.to_owned())
}

/// SHA-256 of the exact bytes, as hex: what an editor sends back to say which version it changed.
pub(crate) fn digest(bytes: &[u8]) -> String {
    super::mcp::digest(bytes)
}

/// The refusal of a save whose file changed since the editor read it.
pub(crate) fn stale(what: &str) -> String {
    format!("This {what} changed outside the app since it was opened. Reload it to see the change; nothing was saved.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changed_keys_move_and_everything_else_stays_in_place() {
        let text = "---\r\n# my notes\r\ndescription: old\r\nmodel: opus\r\ntools:\r\n  - read_file\r\n  - grep\r\ncolor: red\r\n---\r\nBody\r\n";
        let parts = split(text).unwrap();
        let out = rewrite(
            &parts,
            &[
                ("description", Edit::Set(vec!["description: new".into()])),
                ("tools", Edit::Set(vec!["tools: [a]".into()])),
                ("color", Edit::Keep),
                ("icon", Edit::Set(vec!["icon: map".into()])),
            ],
            eol(text),
            false,
        );
        assert_eq!(
            out,
            "---\r\n# my notes\r\ndescription: new\r\nmodel: opus\r\ntools: [a]\r\ncolor: red\r\nicon: map\r\n---\r\n"
        );
        assert_eq!(parts.body, "Body\r\n");
    }

    #[test]
    fn a_removed_key_takes_its_continuation_and_duplicates_along() {
        let text = "---\ndescription: |\n  two\n\n  lines\nkeep: 1\ndescription: again\n---";
        let parts = split(text).unwrap();
        let out = rewrite(&parts, &[("description", Edit::Remove)], "\n", false);
        assert_eq!(out, "---\nkeep: 1\n---\n");
        assert_eq!(parts.body, "");
    }

    #[test]
    fn top_level_leaves_an_indented_key_alone() {
        let text = "---\nmeta:\n  name: inner\nname: outer\n---\n";
        let parts = split(text).unwrap();
        let out = rewrite(
            &parts,
            &[("name", Edit::Set(vec!["name: x".into()]))],
            "\n",
            true,
        );
        assert_eq!(out, "---\nmeta:\n  name: inner\nname: x\n---\n");
    }

    #[test]
    fn a_file_without_both_fences_does_not_split() {
        assert!(split("no frontmatter").is_none());
        assert!(split("---\ndescription: d\n").is_none());
        let parts = split("\u{feff}---\n---\nbody").unwrap();
        assert_eq!(parts.bom, "\u{feff}");
        assert_eq!(parts.body, "body");
    }

    #[test]
    fn a_value_is_quoted_only_when_plain_yaml_would_misread_it() {
        assert_eq!(scalar("Reviews a diff").unwrap(), "Reviews a diff");
        assert_eq!(scalar("Tag: then publish").unwrap(), "'Tag: then publish'");
        assert_eq!(scalar("[file]").unwrap(), "'[file]'");
        assert_eq!(scalar("true").unwrap(), "'true'");
        assert_eq!(scalar("2026 plan").unwrap(), "'2026 plan'");
        assert_eq!(scalar("it's: here").unwrap(), "\"it's: here\"");
        assert_eq!(scalar("it's \"both\": x"), None);
        assert_eq!(scalar("C:\\path's: x"), None);
    }

    #[test]
    fn a_new_file_uses_the_given_line_end() {
        let text = new_file(
            &[
                ("description", Edit::Set(vec!["description: d".into()])),
                ("tools", Edit::Remove),
            ],
            "line one\nline two",
            "\n",
        );
        assert_eq!(text, "---\ndescription: d\n---\n\nline one\nline two\n");
    }
}
