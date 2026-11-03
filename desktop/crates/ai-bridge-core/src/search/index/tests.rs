//! Ports `backend/src/core/features/__tests__/conversation-search.test.ts`, and adds the cases the
//! Rust shape needs (the async page, the idle timer, a page already loading).
//!
//! Every test works in a temporary Claude config directory. The Node test that resolved a WSL UNC
//! working directory has no counterpart: the desktop app runs on the machine that owns the paths
//! (`project_sessions_path`).

use super::*;
use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::time::SystemTime;

/// A page may take a minute: the tests count records and bytes, never milliseconds, and a busy
/// machine must not end a page early.
const ROOMY: Duration = Duration::from_secs(60);

fn index() -> ConversationSearchIndex {
    ConversationSearchIndex::new().with_page_budget(ROOMY)
}

struct Fixture {
    _dir: tempfile::TempDir,
    config: PathBuf,
    project: PathBuf,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let config = real_path(dir.path()).unwrap();
    // `/work` is stored under `-work`.
    let project = config.join("projects").join("-work");
    std::fs::create_dir_all(&project).unwrap();
    Fixture {
        _dir: dir,
        config,
        project,
    }
}

impl Fixture {
    fn request(&self) -> SearchRequest {
        SearchRequest::new("window-a", "needle", "/work", &self.config)
    }

    fn page(&self, index: &ConversationSearchIndex, request: &SearchRequest) -> SearchPage {
        index.search_blocking(request).unwrap()
    }

    fn transcript(&self, entries: &[Value], name: &str) {
        let text: String = entries.iter().map(|e| format!("{e}\n")).collect();
        std::fs::write(self.project.join(format!("{name}.jsonl")), text).unwrap();
    }

    /// Every page of a search, results in order, and the last page.
    fn drain(
        &self,
        index: &ConversationSearchIndex,
        mut request: SearchRequest,
    ) -> (Vec<SearchResult>, SearchPage) {
        let mut found = Vec::new();
        let mut pages = 0;
        loop {
            let page = index.search_blocking(&request).unwrap();
            found.extend(page.results.clone());
            pages += 1;
            assert!(pages < 500, "the search does not end");
            match &page.next_cursor {
                Some(cursor) => request.cursor = Some(cursor.clone()),
                None => return (found, page),
            }
        }
    }
}

fn message(uuid: &str, text: &str) -> Value {
    json!({ "type": "user", "uuid": uuid, "cwd": "/work", "message": { "content": text } })
}

fn uuids(results: &[SearchResult]) -> Vec<&str> {
    results.iter().map(|r| r.message_uuid.as_str()).collect()
}

fn error_of(result: Result<SearchPage, SearchError>) -> String {
    result.unwrap_err().0
}

#[test]
fn pages_matching_text_without_duplicates_and_preserves_exact_session_and_message_identities() {
    let f = fixture();
    f.transcript(
        &[
            message("m1", "needle"),
            message("m2", "needle"),
            message("m3", "needle"),
        ],
        "session-a",
    );
    let index = index();
    let mut request = f.request();
    request.limit = Some(1.0);
    let mut found = Vec::new();
    loop {
        let page = f.page(&index, &request);
        assert!(page.results.len() <= 1);
        found.extend(page.results);
        match page.next_cursor {
            Some(cursor) => request.cursor = Some(cursor),
            None => break,
        }
    }
    assert_eq!(uuids(&found), ["m1", "m2", "m3"]);
    assert_eq!(found[0].session_id, "session-a");
    assert_eq!(found[0].working_dir, "/work");
    assert_eq!(found[0].source_message_uuid, "m1");
}

#[test]
fn searches_actual_commands_and_outputs_and_navigates_outputs_to_the_owning_tool_card() {
    let f = fixture();
    f.transcript(
        &[
            json!({ "type": "assistant", "uuid": "assistant-1", "cwd": "/work", "message": { "content": [
                { "type": "tool_use", "id": "tool1", "name": "Bash", "input": { "command": "printf NEEDLE" } }] } }),
            json!({ "type": "user", "uuid": "result-1", "cwd": "/work", "message": { "content": [
                { "type": "tool_result", "tool_use_id": "tool1", "content": "finished needle output" }] } }),
        ],
        "session-a",
    );
    let page = f.page(&index(), &f.request());
    assert_eq!(page.results.len(), 2);
    assert_eq!(page.results[1].message_uuid, "assistant-1");
    assert_eq!(page.results[1].source_message_uuid, "result-1");
    assert!(page.results[1].snippet.contains("finished needle output"));
}

#[test]
fn does_not_index_embedded_image_data_as_conversation_text() {
    let f = fixture();
    f.transcript(
        &[
            json!({ "type": "user", "uuid": "img", "cwd": "/work", "message": { "content": [
            { "type": "image", "source": { "type": "base64", "data": "needle" } }] } }),
        ],
        "session-a",
    );
    assert!(f.page(&index(), &f.request()).results.is_empty());
}

#[test]
fn selects_the_matching_tool_when_one_output_entry_carries_multiple_results() {
    let f = fixture();
    f.transcript(
        &[
            json!({ "type": "assistant", "uuid": "assistant-a", "cwd": "/work", "message": { "content": [
                { "type": "tool_use", "id": "tool-a", "name": "Bash", "input": { "command": "first" } }] } }),
            json!({ "type": "assistant", "uuid": "assistant-b", "cwd": "/work", "message": { "content": [
                { "type": "tool_use", "id": "tool-b", "name": "Bash", "input": { "command": "second" } }] } }),
            json!({ "type": "user", "uuid": "outputs", "cwd": "/work", "message": { "content": [
                { "type": "tool_result", "tool_use_id": "tool-a", "content": "needle from first" },
                { "type": "tool_result", "tool_use_id": "tool-b", "content": "other result" }] } }),
        ],
        "session-a",
    );
    let index = index();
    assert_eq!(
        f.page(&index, &f.request()).results[0].message_uuid,
        "assistant-a"
    );
    let mut other = f.request();
    other.query = "other result".into();
    assert_eq!(
        f.page(&index, &other).results[0].message_uuid,
        "assistant-b"
    );
}

#[test]
fn bounds_each_work_slice_even_if_no_text_matches_and_continues_on_demand() {
    let f = fixture();
    let entries: Vec<Value> = (0..2500)
        .map(|i| message(&format!("m{i}"), "other text"))
        .collect();
    f.transcript(&entries, "session-a");
    let page = f.page(&index(), &f.request());
    assert!(page.results.is_empty());
    assert!(page.next_cursor.is_some());
}

#[test]
fn clamps_caller_limits_and_rejects_cursors_belonging_to_another_window() {
    let f = fixture();
    let entries: Vec<Value> = (0..100)
        .map(|i| message(&format!("m{i}"), "needle"))
        .collect();
    f.transcript(&entries, "session-a");
    let index = index();
    let mut request = f.request();
    request.limit = Some(10_000.0);
    let page = f.page(&index, &request);
    assert!(page.results.len() <= 50);
    let mut other = f.request();
    other.owner = "another-window".into();
    other.cursor = page.next_cursor.clone();
    assert!(error_of(index.search_blocking(&other)).contains("expired"));
    // The right window can still continue.
    request.cursor = page.next_cursor;
    assert!(index.search_blocking(&request).is_ok());
}

#[test]
fn a_limit_that_is_not_a_number_means_thirty_and_a_fraction_floors() {
    let f = fixture();
    let entries: Vec<Value> = (0..100)
        .map(|i| message(&format!("m{i}"), "needle"))
        .collect();
    f.transcript(&entries, "session-a");
    let index = index();
    let mut request = f.request();
    request.limit = Some(f64::NAN);
    assert_eq!(f.page(&index, &request).results.len(), 30);
    request.limit = Some(2.9);
    assert_eq!(f.page(&index, &request).results.len(), 2);
    request.limit = Some(-4.0);
    assert_eq!(f.page(&index, &request).results.len(), 1);
}

#[test]
fn invalidates_changed_files_instead_of_returning_stale_cached_text() {
    let f = fixture();
    f.transcript(&[message("m1", "old needle")], "session-a");
    let index = index();
    assert!(f.page(&index, &f.request()).results[0]
        .snippet
        .contains("old needle"));
    f.transcript(&[message("m2", "newer needle content")], "session-a");
    assert_eq!(f.page(&index, &f.request()).results[0].message_uuid, "m2");
}

fn fixed_time() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

fn set_modified(path: &Path, time: SystemTime) {
    OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(time)
        .unwrap();
}

#[test]
fn invalidates_same_size_cached_transcripts_after_rewrite_and_replace_even_when_mtime_is_preserved()
{
    for operation in ["rewrite", "replace"] {
        let f = fixture();
        let path = f.project.join("session-a.jsonl");
        f.transcript(&[message("m1", "old needle")], "session-a");
        // A precisely representable timestamp, so the modification time stays identical.
        set_modified(&path, fixed_time());
        let before = std::fs::metadata(&path).unwrap();
        let index = index();
        assert_eq!(
            f.page(&index, &f.request()).results[0].source_message_uuid,
            "m1"
        );
        assert_eq!(
            index.cached_files(),
            1,
            "{operation}: the first search is cached"
        );

        // Windows takes the change time from a clock that moves in ticks of about 16 ms, so a
        // rewrite within the tick of the first write would carry the same change time and look
        // unchanged. Wait past the tick: this test is about the restored modification time.
        std::thread::sleep(Duration::from_millis(50));
        let replacement = format!("{}\n", message("m2", "new needle"));
        let target = if operation == "rewrite" {
            path.clone()
        } else {
            f.project.join("replacement.tmp")
        };
        std::fs::write(&target, replacement).unwrap();
        set_modified(&target, fixed_time());
        if operation == "replace" {
            std::fs::rename(&target, &path).unwrap();
        }
        let after = std::fs::metadata(&path).unwrap();
        assert_eq!(after.len(), before.len(), "{operation}");
        assert_eq!(
            after.modified().unwrap(),
            before.modified().unwrap(),
            "{operation}"
        );
        assert_eq!(
            f.page(&index, &f.request()).results[0].source_message_uuid,
            "m2",
            "{operation}"
        );
    }
}

#[test]
fn bounds_the_count_of_cached_empty_transcripts_independently_of_text_bytes() {
    let f = fixture();
    let index = index();
    // One file per query ensures evicted paths cannot be immediately reinserted by the next
    // query, while exercising actual zero-row cache admission.
    for i in 0..514 {
        let path = f.project.join(format!("empty-{i}.jsonl"));
        std::fs::write(&path, "").unwrap();
        f.page(&index, &f.request());
        std::fs::remove_file(&path).unwrap();
    }
    assert!(index.cached_files() <= 512, "{}", index.cached_files());
    assert!(index.cached_files() > 0);
}

#[test]
fn includes_navigation_metadata_when_deciding_whether_a_transcript_fits_the_small_file_cache() {
    let f = fixture();
    let blocks: Vec<Value> = (0..20_000)
        .map(|_| json!({ "type": "text", "text": "x" }))
        .collect();
    f.transcript(
        &[json!({ "type": "user", "uuid": "many-blocks", "cwd": "/work", "message": { "content": blocks } })],
        "session-a",
    );
    let index = index();
    f.drain(&index, f.request());
    assert_eq!(index.cached_files(), 0);
}

#[test]
fn caches_a_small_transcript_so_the_second_search_reads_it_from_memory() {
    let f = fixture();
    f.transcript(
        &[message("m1", "needle one"), message("m2", "other")],
        "session-a",
    );
    let index = index();
    let (first, _) = f.drain(&index, f.request());
    assert_eq!(index.cached_files(), 1);
    let (second, _) = f.drain(&index, f.request());
    assert_eq!(first, second);
    let mut again = f.request();
    again.query = "other".into();
    assert_eq!(uuids(&f.drain(&index, again).0), ["m2"]);
}

#[test]
fn ignores_link_transcripts_and_refuses_cancellation_immediately() {
    let f = fixture();
    let outside = f.config.join("outside.jsonl");
    std::fs::write(&outside, format!("{}\n", message("secret", "needle"))).unwrap();
    let link = f.project.join("escape.jsonl");
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&outside, &link).is_ok();
    // Creating Windows file links needs Developer Mode or admin rights; without them there is
    // nothing to ignore, and the rest of the test still holds.
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(&outside, &link).is_ok();
    #[cfg(not(any(unix, windows)))]
    let made = false;
    let _ = made;
    assert!(f.page(&index(), &f.request()).results.is_empty());

    let token = CancelToken::new();
    token.cancel();
    let mut request = f.request();
    request.signal = Some(token);
    assert!(error_of(index().search_blocking(&request)).contains("cancelled"));
}

#[test]
fn keeps_client_paths_inside_the_configured_claude_projects_directory() {
    let f = fixture();
    f.transcript(&[message("m1", "needle")], "session-a");
    let index = index();
    let mut climbing = f.request();
    climbing.working_dir = "../../etc".into();
    assert!(f.page(&index, &climbing).results.is_empty());
    let mut forged = f.request();
    forged.cursor = Some("../../etc/passwd".into());
    assert!(error_of(index.search_blocking(&forged)).contains("expired"));
}

#[test]
fn resumes_partial_utf8_json_lines_across_byte_slices_without_losing_a_match_or_the_following_row()
{
    let f = fixture();
    let query = "ışık needle";
    // Put a multibyte character over the exact first work-slice boundary.
    let prefix = r#"{"type":"user","uuid":"large","cwd":"/work","message":{"content":""#;
    let padding = "x".repeat(512 * 1024 - prefix.len() - 1);
    let large = format!("{prefix}{padding}{query}{}\"}}}}", "z".repeat(600 * 1024));
    std::fs::write(
        f.project.join("large-session.jsonl"),
        format!("{large}\n{}", message("after", query)),
    )
    .unwrap();
    let index = index();
    let mut request = f.request();
    request.query = query.into();
    let first = f.page(&index, &request);
    assert!(first.results.is_empty());
    assert!(first.next_cursor.is_some());
    let mut found = Vec::new();
    let mut cursor = first.next_cursor;
    let mut slices = 0;
    while let Some(next) = cursor {
        slices += 1;
        assert!(slices < 12, "too many slices");
        request.cursor = Some(next);
        let page = f.page(&index, &request);
        found.extend(page.results);
        cursor = page.next_cursor;
    }
    assert_eq!(uuids(&found), ["large", "after"]);
    assert!(found[0].snippet.contains(query));
}

#[test]
fn yields_before_reading_a_newline_free_oversized_line_and_skips_it_once_before_the_next_match() {
    let f = fixture();
    std::fs::write(
        f.project.join("oversized.jsonl"),
        format!(
            "{}\n{}\n{}",
            "x".repeat(9 * 1024 * 1024),
            "",
            message("after", "needle")
        ),
    )
    .unwrap();
    let index = index();
    let mut request = f.request();
    let mut page = f.page(&index, &request);
    assert_eq!(page.skipped_entries, 0);
    assert!(page.next_cursor.is_some());
    let mut found = Vec::new();
    let mut slices = 0;
    while let Some(cursor) = page.next_cursor.clone() {
        slices += 1;
        assert!(slices < 30, "too many slices");
        request.cursor = Some(cursor);
        page = f.page(&index, &request);
        found.extend(page.results.clone());
    }
    assert!(slices > 10, "{slices}");
    assert_eq!(page.skipped_entries, 1);
    assert_eq!(uuids(&found), ["after"]);
}

#[test]
fn discovers_many_projects_incrementally_and_visits_each_transcript_once() {
    let f = fixture();
    for index in 0..150 {
        let project = f.config.join("projects").join(format!("project-{index}"));
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(
            project.join(format!("session-{index}.jsonl")),
            message(&format!("m{index}"), "needle").to_string(),
        )
        .unwrap();
    }
    let index = index();
    let mut absent = f.request();
    absent.all_projects = true;
    absent.query = "absent".into();
    let initial = f.page(&index, &absent);
    assert!(initial.next_cursor.is_some());
    assert!(initial.total_files < 150, "{}", initial.total_files);

    // The next query starts from scratch and releases the previous directory cursors.
    let mut request = f.request();
    request.all_projects = true;
    request.limit = Some(50.0);
    let (found, last) = f.drain(&index, request);
    assert_eq!(found.len(), 150);
    let distinct: std::collections::HashSet<&str> = uuids(&found).into_iter().collect();
    assert_eq!(distinct.len(), 150);
    assert_eq!(last.next_cursor, None);
    assert_eq!(
        index.open_cursors(),
        0,
        "a finished search leaves no cursor"
    );
}

#[test]
fn releases_the_cursor_and_its_partial_line_when_cancelled_between_slices() {
    let f = fixture();
    std::fs::write(f.project.join("large.jsonl"), "x".repeat(2 * 1024 * 1024)).unwrap();
    let index = index();
    let request = f.request();
    let page = f.page(&index, &request);
    let cursor = page.next_cursor.clone().expect("a second slice is waiting");
    let watch = index.watch_cursor(&cursor).expect("the cursor is open");
    assert!(watch.upgrade().is_some());

    index.cancel(&request.owner, None);
    assert!(
        watch.upgrade().is_none(),
        "the directory listing and the line are released"
    );
    assert_eq!(index.open_cursors(), 0);
    let mut resumed = f.request();
    resumed.cursor = Some(cursor);
    assert!(error_of(index.search_blocking(&resumed)).contains("expired"));
}

#[test]
fn cancels_paused_pages_by_current_request_identity_without_cancelling_a_newer_page() {
    let f = fixture();
    std::fs::write(f.project.join("large.jsonl"), "x".repeat(2 * 1024 * 1024)).unwrap();
    let index = index();
    let mut request = f.request();
    request.cancellation_id = Some("first-page".into());
    let first = f.page(&index, &request);
    request.cancellation_id = Some("second-page".into());
    request.cursor = first.next_cursor;
    let second = f.page(&index, &request);
    index.cancel(&request.owner, Some("first-page"));
    request.cancellation_id = Some("third-page".into());
    request.cursor = second.next_cursor;
    let third = f.page(&index, &request);
    assert!(third.next_cursor.is_some());
    index.cancel(&request.owner, Some("third-page"));
    request.cursor = third.next_cursor;
    assert!(error_of(index.search_blocking(&request)).contains("expired"));
}

#[test]
fn a_new_search_closes_the_windows_earlier_ones_and_only_its_own() {
    let f = fixture();
    std::fs::write(f.project.join("large.jsonl"), "x".repeat(2 * 1024 * 1024)).unwrap();
    let index = index();
    let mine = f.page(&index, &f.request());
    let mut other_window = f.request();
    other_window.owner = "window-b".into();
    let theirs = f.page(&index, &other_window);
    assert_eq!(index.open_cursors(), 2);
    // A fresh search by window A: its older cursor goes, window B's stays.
    f.page(&index, &f.request());
    assert_eq!(index.open_cursors(), 2);
    let mut resume_mine = f.request();
    resume_mine.cursor = mine.next_cursor;
    assert!(error_of(index.search_blocking(&resume_mine)).contains("expired"));
    other_window.cursor = theirs.next_cursor;
    assert!(index.search_blocking(&other_window).is_ok());
}

#[test]
fn at_most_eight_searches_stay_open_and_the_oldest_goes_first() {
    let f = fixture();
    std::fs::write(f.project.join("large.jsonl"), "x".repeat(2 * 1024 * 1024)).unwrap();
    let index = index();
    let mut first = None;
    for window in 0..9 {
        let mut request = f.request();
        request.owner = format!("window-{window}");
        let page = f.page(&index, &request);
        if window == 0 {
            first = page.next_cursor;
        }
    }
    assert_eq!(index.open_cursors(), 8);
    let mut resume = f.request();
    resume.owner = "window-0".into();
    resume.cursor = first;
    assert!(error_of(index.search_blocking(&resume)).contains("expired"));
}

#[test]
fn bounds_retained_tool_ownership_metadata_and_reports_a_truncated_scope_before_the_next_transcript(
) {
    let f = fixture();
    f.transcript(
        &[json!({ "type": "assistant", "uuid": "tool-owner", "cwd": "/work", "message": { "content": [
            { "type": "tool_use", "id": "x".repeat(3 * 1024 * 1024), "name": "Bash", "input": { "command": "needle" } }] } })],
        "oversized-tool",
    );
    f.transcript(&[message("safe-after", "needle")], "normal");
    let (found, last) = f.drain(&index(), f.request());
    assert!(last.scope_truncated);
    assert_eq!(last.skipped_entries, 1);
    let sources: Vec<&str> = found
        .iter()
        .map(|r| r.source_message_uuid.as_str())
        .collect();
    assert_eq!(sources, ["safe-after"]);
}

#[test]
fn maps_text_array_workflow_notifications_to_their_visible_owning_assistant() {
    let f = fixture();
    f.transcript(
        &[
            json!({ "type": "assistant", "uuid": "assistant", "cwd": "/work", "message": { "content": [
                { "type": "tool_use", "id": "workflow", "name": "Task", "input": { "prompt": "work" } }] } }),
            json!({ "type": "user", "uuid": "hidden-notification", "cwd": "/work", "message": { "content": [
                { "type": "text", "text": "<task-notification><tool-use-id>workflow</tool-use-id>" },
                { "type": "text", "text": "<summary>needle result</summary></task-notification>" }] } }),
        ],
        "session-a",
    );
    let result = &f.page(&index(), &f.request()).results[0];
    assert_eq!(result.source_message_uuid, "hidden-notification");
    assert_eq!(result.message_uuid, "assistant");
}

#[test]
fn a_transcript_that_changes_between_pages_ends_the_search() {
    let f = fixture();
    // Big enough for several pages.
    let line = format!("{}\n", message("m", &format!("other {}", "y".repeat(500))));
    std::fs::write(f.project.join("session-a.jsonl"), line.repeat(3000)).unwrap();
    let index = index();
    let mut request = f.request();
    let first = f.page(&index, &request);
    request.cursor = first.next_cursor;
    let mut file = OpenOptions::new()
        .append(true)
        .open(f.project.join("session-a.jsonl"))
        .unwrap();
    std::io::Write::write_all(
        &mut file, b"{}
",
    )
    .unwrap();
    drop(file);
    assert_eq!(
        error_of(index.search_blocking(&request)),
        "Conversation changed during search; start again"
    );
    // The failed search is closed.
    assert_eq!(index.open_cursors(), 0);
}

#[test]
fn rejects_queries_that_are_too_short_or_too_long_and_directories_that_are_absurd() {
    let f = fixture();
    let index = index();
    for query in ["", " a ", "x"] {
        let mut request = f.request();
        request.query = query.into();
        assert_eq!(
            error_of(index.search_blocking(&request)),
            "Search needs 2–300 characters"
        );
    }
    let mut long = f.request();
    long.query = "q".repeat(301);
    assert!(index.search_blocking(&long).is_err());
    let mut absurd = f.request();
    absurd.working_dir = "d".repeat(4097);
    assert_eq!(
        error_of(index.search_blocking(&absurd)),
        "Invalid working directory"
    );
}

#[test]
fn a_config_directory_without_projects_is_an_empty_search() {
    let dir = tempfile::tempdir().unwrap();
    let request = SearchRequest::new("w", "needle", "/work", dir.path());
    let page = index().search_blocking(&request).unwrap();
    assert_eq!(page, SearchPage::empty());
}

#[test]
fn skips_a_line_that_is_not_json_and_counts_it() {
    let f = fixture();
    std::fs::write(
        f.project.join("session-a.jsonl"),
        format!("not json\n\nnull\n[1]\n{}\n", message("m1", "needle")),
    )
    .unwrap();
    let (found, last) = f.drain(&index(), f.request());
    assert_eq!(uuids(&found), ["m1"]);
    // "not json" and "null" are unusable; the blank line, `[1]` and the message are not skips.
    assert_eq!(last.skipped_entries, 2);
}

#[test]
fn the_last_line_without_a_newline_is_read() {
    let f = fixture();
    std::fs::write(
        f.project.join("session-a.jsonl"),
        format!("{}\n{}", message("m1", "needle"), message("m2", "needle")),
    )
    .unwrap();
    let (found, _) = f.drain(&index(), f.request());
    assert_eq!(uuids(&found), ["m1", "m2"]);
}

#[test]
fn a_page_is_refused_while_the_same_search_is_still_loading_one() {
    let f = fixture();
    std::fs::write(f.project.join("large.jsonl"), "x".repeat(2 * 1024 * 1024)).unwrap();
    let index = index();
    let mut request = f.request();
    let first = f.page(&index, &request);
    let cursor = first.next_cursor.unwrap();
    index
        .cursor(&cursor)
        .unwrap()
        .busy
        .store(true, Ordering::SeqCst);
    request.cursor = Some(cursor.clone());
    assert_eq!(
        error_of(index.search_blocking(&request)),
        "A search page is already loading"
    );
    // The page that is running is not disturbed: the cursor is still there.
    assert!(index.cursor(&cursor).is_some());
}

#[test]
fn the_results_serialise_like_the_node_page() {
    let f = fixture();
    f.transcript(&[message("m1", "needle")], "session-a");
    let page = f.page(&index(), &f.request());
    let text = serde_json::to_string(&page).unwrap();
    assert!(
        text.starts_with(r#"{"results":[{"workingDir":"/work","sessionId":"session-a","messageUuid":"m1","sourceMessageUuid":"m1","role":"user","title":"needle","snippet":"needle"}],"nextCursor":"#),
        "{text}"
    );
    assert!(
        text.ends_with(
            r#","scannedFiles":1,"totalFiles":1,"skippedEntries":0,"scopeTruncated":false}"#
        ),
        "{text}"
    );
    let keys: Vec<String> = page.to_fields().keys().cloned().collect();
    assert_eq!(
        keys,
        [
            "results",
            "nextCursor",
            "scannedFiles",
            "totalFiles",
            "skippedEntries",
            "scopeTruncated"
        ]
    );
}

#[tokio::test]
async fn the_async_page_runs_on_the_blocking_pool_and_pages_like_the_blocking_one() {
    let f = fixture();
    let entries: Vec<Value> = (0..3)
        .map(|i| message(&format!("m{i}"), "needle"))
        .collect();
    f.transcript(&entries, "session-a");
    let index = Arc::new(index());
    let mut request = f.request();
    request.limit = Some(1.0);
    let mut found = Vec::new();
    loop {
        let page = index.search(request.clone()).await.unwrap();
        found.extend(page.results);
        match page.next_cursor {
            Some(cursor) => request.cursor = Some(cursor),
            None => break,
        }
    }
    assert_eq!(uuids(&found), ["m0", "m1", "m2"]);
}

#[tokio::test]
async fn a_search_nobody_comes_back_to_is_closed_when_its_time_is_up() {
    let f = fixture();
    std::fs::write(f.project.join("large.jsonl"), "x".repeat(2 * 1024 * 1024)).unwrap();
    let index = Arc::new(ConversationSearchIndex::with_ttl(Duration::from_millis(
        150,
    )));
    let page = index.search(f.request()).await.unwrap();
    assert!(page.next_cursor.is_some());
    assert_eq!(index.open_cursors(), 1);
    let deadline = Instant::now() + Duration::from_secs(5);
    while index.open_cursors() > 0 {
        assert!(
            Instant::now() < deadline,
            "the idle cursor was never closed"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn a_search_that_keeps_getting_pages_is_not_closed_by_an_older_timer() {
    let f = fixture();
    std::fs::write(f.project.join("large.jsonl"), "x".repeat(8 * 1024 * 1024)).unwrap();
    let ttl = Duration::from_millis(1500);
    let index = Arc::new(ConversationSearchIndex::with_ttl(ttl).with_page_budget(ROOMY));
    let mut request = f.request();
    let mut page = index.search(request.clone()).await.unwrap();
    // Ask for the next page well inside the idle time, for longer than one idle time: the timer
    // armed after the first page must not close a search that was used since.
    let started = Instant::now();
    while started.elapsed() < ttl + Duration::from_millis(600) {
        tokio::time::sleep(Duration::from_millis(300)).await;
        request.cursor = page.next_cursor.clone();
        page = index.search(request.clone()).await.unwrap();
        assert!(page.next_cursor.is_some(), "the file has pages to spare");
    }
    assert_eq!(index.open_cursors(), 1);
}
