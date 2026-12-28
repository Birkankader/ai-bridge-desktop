//! Which pages come back: the allowlist of `desktop-state.json` routes.
//!
//! A saved route is the page's path and query as the window had it. Only these kinds of page are
//! restored, and only in the shape the page itself produces:
//!
//! * `sessions/new` and `sessions/<id>` (one segment after `sessions/`);
//! * `settings`, and `settings/<category>` (up to three segments);
//! * `teams`, `agents` and `skills`, each with one segment after it or none: the tabs of the Teams,
//!   Agents and Skills area and one team, agent or skill in its editor. They belong to no project.
//! * `board`, the Jira board, `scheduled`, the scheduled tasks, `guide`, the guide, `office`, the
//!   office, and `mail`, the mail, each with no segment after it. They belong to no project either.
//!
//! **The chat and settings pages need a `workingDir`.** Such a page is the project's: without one
//! it sends the window to the project selector (`WorkingDirContext`), which is not a page that comes back, so such a window
//! would be restored, moved away and dropped from the file a moment later. The pages the app
//! writes always carry it; only a file edited by hand does not.
//!
//! The query may hold only the keys the page reads: `workingDir`, `workspace` and `rootUp`. A key
//! twice, a key the page does not know, a fragment, a segment that is `.` or `..` (also when it is
//! written with percent escapes: `%2e%2E`, in any mix), or a character that the page's own URLs
//! never carry drops the window from the restore. The check is on the text; the window is still
//! opened with `WebviewUrl::App`, so it cannot leave the app's own pages whatever the file says
//! (`windows::is_app_url` keeps it there afterwards).
//!
//! `diff/<id>` is not on the list on purpose: a review window belongs to one tool call and is
//! transient. The project selector (`/`) is not either: a start with nothing to restore is already
//! that page.

/// The query keys of a restorable page (`WORKING_DIR_PARAM_KEY`, `WORKSPACE_PARAM_KEY` and
/// `ROOT_UP_PARAM_KEY` of the webview).
pub const KNOWN_QUERY_KEYS: [&str; 3] = ["workingDir", "workspace", "rootUp"];

/// The key every restorable page needs.
const WORKING_DIR_KEY: &str = "workingDir";

const MAX_ROUTE_LEN: usize = 4096;
const MAX_VALUE_LEN: usize = 2048;
const MAX_SETTINGS_SEGMENTS: usize = 3;
/// The pages that need no project: the tabs of the Teams, Agents and Skills area.
const GLOBAL_AREAS: [&str; 3] = ["teams", "agents", "skills"];
/// The pages that are one page with no project: the Jira board, the scheduled tasks, the guide, the
/// office and the mail.
const GLOBAL_PAGES: [&str; 5] = ["board", "scheduled", "guide", "office", "mail"];

/// The route normalized (no leading slash, no empty query), or `None` when the page does not come
/// back.
pub fn restorable_route(route: &str) -> Option<String> {
    if route.is_empty() || route.len() > MAX_ROUTE_LEN {
        return None;
    }
    let route = route.strip_prefix('/').unwrap_or(route);
    let (path, query) = match route.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (route, None),
    };

    let segments: Vec<&str> = path.split('/').collect();
    if !segments.iter().all(|segment| path_segment_ok(segment)) {
        return None;
    }
    let page_ok = match segments.as_slice() {
        ["sessions", _] => true,
        ["settings", rest @ ..] => rest.len() < MAX_SETTINGS_SEGMENTS,
        [area] | [area, _] if GLOBAL_AREAS.contains(area) => true,
        [page] => GLOBAL_PAGES.contains(page),
        _ => false,
    };
    if !page_ok {
        return None;
    }
    // The Teams, Agents and Skills tabs belong to no project: they come back with the project their
    // window had, or none.
    let needs_working_dir =
        !GLOBAL_AREAS.contains(&segments[0]) && !GLOBAL_PAGES.contains(&segments[0]);

    match query {
        None | Some("") if needs_working_dir => None,
        None | Some("") => Some(path.to_owned()),
        Some(query) => query_ok(query, needs_working_dir).then(|| format!("{path}?{query}")),
    }
}

/// A path segment as the page writes it: letters, digits, `.`, `-`, `_`, `~` and `%XX` escapes. Not
/// empty, and not a segment that climbs (`.`, `..`).
fn path_segment_ok(segment: &str) -> bool {
    !segment.is_empty()
        && !is_dot_segment(segment)
        && escaped_text_ok(segment, |c| {
            c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '~')
        })
}

/// `.` or `..`, as a URL parser reads them: `%2e` and `%2E` are a dot too, in any mix
/// (`%2e%2E`, `.%2e`, ...), and `Url::join` would climb with them.
fn is_dot_segment(segment: &str) -> bool {
    let decoded = segment.to_ascii_lowercase().replace("%2e", ".");
    decoded == "." || decoded == ".."
}

/// The query is valid, and has the `workingDir` when the page needs one.
fn query_ok(query: &str, needs_working_dir: bool) -> bool {
    let mut seen: Vec<&str> = Vec::new();
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            return false;
        };
        if !KNOWN_QUERY_KEYS.contains(&key) || seen.contains(&key) {
            return false;
        }
        seen.push(key);
        let value_ok = !value.is_empty()
            && value.len() <= MAX_VALUE_LEN
            && escaped_text_ok(value, |c| {
                // What `encodeURIComponent` leaves alone, plus the sub-delimiters and `:` `@` `/`
                // that a URL parser leaves in a query.
                c.is_ascii_alphanumeric()
                    || matches!(
                        c,
                        '.' | '-'
                            | '_'
                            | '~'
                            | '!'
                            | '$'
                            | '\''
                            | '('
                            | ')'
                            | '*'
                            | '+'
                            | ','
                            | ';'
                            | ':'
                            | '@'
                            | '/'
                    )
            });
        if !value_ok {
            return false;
        }
        if key == "rootUp" && !(value.len() <= 3 && value.bytes().all(|b| b.is_ascii_digit())) {
            return false;
        }
    }
    !needs_working_dir || seen.contains(&WORKING_DIR_KEY)
}

/// Every character is `plain`, or a `%` followed by two hex digits. Non-ASCII text is never plain:
/// a URL read back from a window is already percent-encoded.
fn escaped_text_ok(text: &str, plain: impl Fn(char) -> bool) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c == '%' {
            let hex = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_hexdigit);
            if !(hex(i + 1) && hex(i + 2)) {
                return false;
            }
            i += 3;
        } else if bytes[i].is_ascii() && plain(c) {
            i += 1;
        } else {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_and_settings_pages_come_back_with_the_queries_the_page_writes() {
        for (saved, expected) in [
            (
                "sessions/new?workingDir=%2Fp",
                "sessions/new?workingDir=%2Fp",
            ),
            (
                "/sessions/new?workingDir=%2Fp",
                "sessions/new?workingDir=%2Fp",
            ),
            (
                "sessions/new?workingDir=C%3A%5Cwork%5Cmy%20app",
                "sessions/new?workingDir=C%3A%5Cwork%5Cmy%20app",
            ),
            (
                "sessions/0b1c2d3e-0000-4000-8000-123456789abc?workingDir=%2Fhome%2Fme%2Fp&workspace=ws-1&rootUp=2",
                "sessions/0b1c2d3e-0000-4000-8000-123456789abc?workingDir=%2Fhome%2Fme%2Fp&workspace=ws-1&rootUp=2",
            ),
            // The order of the keys is the page's, and not ours to normalize.
            (
                "sessions/new?workspace=ws-1&workingDir=%2Fp",
                "sessions/new?workspace=ws-1&workingDir=%2Fp",
            ),
            ("settings?workingDir=%2Fp", "settings?workingDir=%2Fp"),
            (
                "settings/model?workingDir=%2Fp",
                "settings/model?workingDir=%2Fp",
            ),
            (
                "settings/claude-code?workingDir=%2Fp",
                "settings/claude-code?workingDir=%2Fp",
            ),
            // `encodeURIComponent` leaves these unescaped.
            (
                "sessions/new?workingDir=%2Fwork%2Fmy%20(app)%27s",
                "sessions/new?workingDir=%2Fwork%2Fmy%20(app)%27s",
            ),
            // A URL parser leaves them in a query as they were typed.
            (
                "sessions/new?workingDir=C:/work/a+b,c;d@e",
                "sessions/new?workingDir=C:/work/a+b,c;d@e",
            ),
        ] {
            assert_eq!(restorable_route(saved).as_deref(), Some(expected), "{saved}");
        }
    }

    // `WorkingDirContext` sends a window without a project to the project selector, which does not
    // come back: such a route would be restored, moved away, and dropped from the file.
    #[test]
    fn a_chat_or_settings_page_without_a_working_dir_is_dropped() {
        for route in [
            "sessions/new",
            "/sessions/new",
            "sessions/new?",
            "sessions/abc",
            "sessions/abc?workspace=ws-1",
            "sessions/abc?rootUp=1",
            "settings",
            "settings/model",
            "settings/model?workspace=ws-1",
            "settings/claude-code?rootUp=2",
        ] {
            assert_eq!(restorable_route(route), None, "{route:?}");
        }
        // With one, the same pages come back.
        for route in [
            "sessions/new?workingDir=%2Fp",
            "sessions/abc?workspace=ws-1&workingDir=%2Fp",
            "settings?workingDir=%2Fp",
            "settings/model?rootUp=1&workingDir=%2Fp",
        ] {
            assert!(restorable_route(route).is_some(), "{route:?}");
        }
    }

    // `Url::join` normalizes `%2e%2e` like `..`: `settings/%2e%2e/switch-account` opened `/`.
    #[test]
    fn a_dot_segment_is_dropped_however_its_dots_are_written() {
        for dot in [
            ".", "..", "%2e", "%2E", "%2e%2e", "%2E%2E", "%2e%2E", "%2E%2e", ".%2e", "%2e.",
            ".%2E", "%2E.",
        ] {
            for route in [
                format!("sessions/{dot}?workingDir=%2Fp"),
                format!("settings/{dot}?workingDir=%2Fp"),
                format!("settings/{dot}/switch-account?workingDir=%2Fp"),
                format!("settings/model/{dot}?workingDir=%2Fp"),
                format!("settings/{dot}/model?workingDir=%2Fp"),
            ] {
                assert_eq!(restorable_route(&route), None, "{route:?}");
            }
        }
        // A name that only has a dot or an escaped dot in it is a name.
        for route in [
            "sessions/a.b?workingDir=%2Fp",
            "sessions/a%2eb?workingDir=%2Fp",
            "sessions/%2e%2e%2e?workingDir=%2Fp",
            "sessions/...?workingDir=%2Fp",
            "sessions/%252e?workingDir=%2Fp",
        ] {
            assert!(restorable_route(route).is_some(), "{route:?}");
        }
    }

    // The Teams page belongs to no project, so it comes back with its window's project or none.
    #[test]
    fn the_teams_page_comes_back_with_or_without_a_project() {
        for (saved, expected) in [
            ("teams", "teams"),
            ("/teams", "teams"),
            ("teams?", "teams"),
            (
                "teams/0b1c2d3e-0000-4000-8000-123456789abc",
                "teams/0b1c2d3e-0000-4000-8000-123456789abc",
            ),
            ("teams?workingDir=%2Fp", "teams?workingDir=%2Fp"),
            (
                "teams/t1?workspace=ws-1&workingDir=%2Fp",
                "teams/t1?workspace=ws-1&workingDir=%2Fp",
            ),
            ("teams?workspace=ws-1", "teams?workspace=ws-1"),
        ] {
            assert_eq!(
                restorable_route(saved).as_deref(),
                Some(expected),
                "{saved:?}"
            );
        }
        for route in [
            "teams/a/b",
            "teams/",
            "teams/..",
            "teams/%2e%2e",
            "teams?row=1",
            "teams?workingDir=%2Fp&workingDir=%2Fq",
            "teams#top",
            "teamsx",
        ] {
            assert_eq!(restorable_route(route), None, "{route:?}");
        }
    }

    // The Agents and Skills tabs are the same kind of page as Teams.
    #[test]
    fn the_board_comes_back_with_or_without_a_project() {
        for (saved, restored) in [
            ("board", "board"),
            ("/board", "board"),
            ("scheduled", "scheduled"),
            ("/scheduled?workingDir=%2Fp", "scheduled?workingDir=%2Fp"),
            ("guide", "guide"),
            ("/guide?workingDir=%2Fp", "guide?workingDir=%2Fp"),
            ("office", "office"),
            ("mail", "mail"),
            ("/office?workingDir=%2Fp", "office?workingDir=%2Fp"),
            (
                "board?workingDir=%2Fp&workspace=ws-1",
                "board?workingDir=%2Fp&workspace=ws-1",
            ),
        ] {
            assert_eq!(
                restorable_route(saved).as_deref(),
                Some(restored),
                "{saved}"
            );
        }
        for saved in [
            "board/1",
            "board/",
            "board?jql=x",
            "boards",
            "board#top",
            "scheduled/1",
            "schedule",
            "guide/plan",
            "guides",
        ] {
            assert_eq!(restorable_route(saved), None, "{saved}");
        }
    }

    #[test]
    fn the_agents_and_skills_tabs_come_back_with_or_without_a_project() {
        for (saved, expected) in [
            ("agents", "agents"),
            ("/agents/gis-crs-reviewer", "agents/gis-crs-reviewer"),
            ("agents?workingDir=%2Fp", "agents?workingDir=%2Fp"),
            ("skills", "skills"),
            ("skills/release_notes", "skills/release_notes"),
            (
                "skills/release?workspace=ws-1&workingDir=%2Fp",
                "skills/release?workspace=ws-1&workingDir=%2Fp",
            ),
        ] {
            assert_eq!(
                restorable_route(saved).as_deref(),
                Some(expected),
                "{saved:?}"
            );
        }
        for route in [
            "agents/a/b",
            "agents/..",
            "skills/%2E%2e",
            "skills?row=1",
            "agentsx",
            "skills/",
        ] {
            assert_eq!(restorable_route(route), None, "{route:?}");
        }
    }

    // The settings page once took a `row` anchor; the webview does not write one any more.
    #[test]
    fn the_row_key_is_not_a_query_key_any_more() {
        assert_eq!(KNOWN_QUERY_KEYS, ["workingDir", "workspace", "rootUp"]);
        for route in [
            "settings/claude-code?workingDir=%2Fp&row=cliPath",
            "settings/claude-code?row=cliPath&workingDir=%2Fp",
            "sessions/new?workingDir=%2Fp&row=1",
        ] {
            assert_eq!(restorable_route(route), None, "{route:?}");
        }
    }

    #[test]
    fn a_review_window_the_project_selector_and_every_other_page_are_dropped() {
        for route in [
            "",
            "/",
            "diff/toolu_01X",
            "diff/toolu_01X?workingDir=%2Fp",
            "/diff/toolu_01X",
            "switch-account",
            "sessions",
            "sessions/",
            "sessions/new/extra",
            "sessions/a/b",
            "settings/a/b/c",
            "settingsx",
            "settings-evil",
            "session/abc",
            "Sessions/new",
            "index.html",
            "http://evil.example/sessions/new",
            "//evil.example/sessions/new",
            "file:///C:/Windows/win.ini",
            "tauri://localhost/sessions/new",
            "javascript:alert(1)",
        ] {
            assert_eq!(restorable_route(route), None, "{route:?}");
        }
    }

    #[test]
    fn a_path_that_climbs_or_carries_odd_characters_is_dropped() {
        for route in [
            "sessions/..",
            "sessions/.",
            "settings/../sessions/new",
            "sessions/a\\b",
            "sessions/a b",
            "sessions/a:b",
            "sessions/%zz",
            "sessions/abc%",
            "sessions/abc%4",
            "sessions/\u{e9}",
            "sessions/new#top",
            "sessions/a\nb",
            "sessions/a\0b",
            "sessions/new?workingDir=%2Fp#frag",
        ] {
            assert_eq!(restorable_route(route), None, "{route:?}");
        }
    }

    #[test]
    fn only_the_queries_the_page_knows_are_accepted() {
        for route in [
            "sessions/new?foo=bar",
            "sessions/new?workingDir=%2Fp&foo=bar",
            "sessions/new?workingDir=%2Fp&workingDir=%2Fq",
            "sessions/new?workingDir",
            "sessions/new?workingDir=",
            "sessions/new?=x",
            "sessions/new?workingDir=%2Fp&&workspace=a",
            "sessions/new?workingDir=%2Fp&",
            "sessions/new?workingDir=a b",
            "sessions/new?workingDir=a\\b",
            "sessions/new?workingDir=%zz",
            "sessions/new?workingDir=%2",
            "sessions/new?workingDir=\u{e9}",
            "sessions/new?workingDir=a=b",
            "sessions/new?workingDir=<script>",
            "sessions/new?rootUp=x",
            "sessions/new?rootUp=-1",
            "sessions/new?rootUp=1000",
            "sessions/new?fallback=%2Fsessions%2Fnew",
            "sessions/new?diagnostics=performance",
        ] {
            assert_eq!(restorable_route(route), None, "{route:?}");
        }
    }

    #[test]
    fn a_route_or_a_value_that_is_far_too_long_is_dropped() {
        let long = format!("sessions/new?workingDir={}", "a".repeat(MAX_VALUE_LEN + 1));
        assert_eq!(restorable_route(&long), None);
        let fine = format!("sessions/new?workingDir={}", "a".repeat(MAX_VALUE_LEN));
        assert!(restorable_route(&fine).is_some());
        assert_eq!(
            restorable_route(&format!("sessions/{}", "a".repeat(MAX_ROUTE_LEN))),
            None
        );
    }
}
