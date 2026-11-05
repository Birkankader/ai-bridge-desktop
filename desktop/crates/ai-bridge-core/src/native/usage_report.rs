//! Token usage of the built-in agent, read from its journals when the user asks for it.
//!
//! No index and no counter is kept: the journal is the record, and this module only reads it. A
//! journal may be hundreds of megabytes of streamed deltas and tool output, so a line is scanned as
//! bytes first and parsed only when it can be a `usage` event, into a small struct that skips every
//! other field. One line above [`MAX_LINE`] is passed over without being held in memory.
//!
//! A provider can report one request's usage in several frames, so the last value of each field wins
//! for that request. A branched chat starts with a byte copy of its source's records: chats are read
//! oldest first and each request is counted once, in the chat that made it.
//!
//! The bounds are the bytes read and the time spent, and the answer says when one stopped the scan.
//! No price is computed here: a provider profile has none, and a made-up price is worse than none.
use super::{provider, search, store::Store};
use crate::time;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A usage line is small; anything larger is a tool's or a provider's text that mentions the word.
const MAX_LINE: usize = 1024 * 1024;
pub(super) const READ_BUFFER: usize = 256 * 1024;
const NEEDLE: &[u8] = b"\"usage\"";
const MINUTES_IN_FOURTEEN_HOURS: i64 = 14 * 60;
/// How many lines may pass between two looks at the clock.
pub(super) const CLOCK_EVERY_LINES: u32 = 1024;

/// The bounds of one report. Tests shrink them.
#[derive(Debug, Clone)]
pub(crate) struct Limits {
    pub max_bytes: u64,
    pub budget: Duration,
    pub max_chats: usize,
    pub max_days: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_bytes: 16 * 1024 * 1024 * 1024,
            budget: Duration::from_secs(30),
            max_chats: 500,
            max_days: 366,
        }
    }
}

#[derive(Deserialize)]
struct Line {
    timestamp: Option<String>,
    event: Event,
}

#[derive(Deserialize)]
struct Event {
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(rename = "requestId")]
    request_id: Option<String>,
    usage: Option<Value>,
}

/// What one model request reported, field by field.
#[derive(Default)]
pub(super) struct Request {
    prompt: Option<u64>,
    cached: Option<u64>,
    completion: Option<u64>,
    at_ms: Option<i64>,
}

impl Request {
    /// What the request reported so far (the last value of each field), for the turn inspector.
    pub(super) fn prompt_tokens(&self) -> Option<u64> {
        self.prompt
    }
    pub(super) fn cached_tokens(&self) -> Option<u64> {
        self.cached
    }
    pub(super) fn completion_tokens(&self) -> Option<u64> {
        self.completion
    }
    pub(super) fn observe(&mut self, usage: &Value, at_ms: Option<i64>) {
        let token = |value: Option<u64>| value.filter(|n| *n <= super::delegation::MAX_SAFE_USAGE);
        if let Some(n) = token(usage["prompt_tokens"].as_u64()) {
            self.prompt = Some(n);
        }
        if let Some(n) = token(usage["completion_tokens"].as_u64()) {
            self.completion = Some(n);
        }
        if let Some(n) = token(provider::cached_prompt_tokens(usage)) {
            self.cached = Some(n);
        }
        if at_ms.is_some() {
            self.at_ms = at_ms;
        }
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Totals {
    requests: u64,
    prompt: u64,
    cached: u64,
    completion: u64,
    /// Requests whose provider said anything about its cache. Zero means "not reported", which is
    /// not the same as a cache that was never hit.
    cache_reported: u64,
}

impl Totals {
    pub(super) fn add(&mut self, request: &Request) {
        self.requests += 1;
        self.prompt = self.prompt.saturating_add(request.prompt.unwrap_or(0));
        self.completion = self
            .completion
            .saturating_add(request.completion.unwrap_or(0));
        if let Some(cached) = request.cached {
            self.cached = self.cached.saturating_add(cached);
            self.cache_reported += 1;
        }
    }

    pub(super) fn write(&self, row: &mut Value) {
        row["requests"] = json!(self.requests);
        row["promptTokens"] = json!(self.prompt);
        row["cachedPromptTokens"] = json!(self.cached);
        row["completionTokens"] = json!(self.completion);
        row["cacheReported"] = json!(self.cache_reported);
    }

    fn weight(&self) -> u64 {
        self.prompt.saturating_add(self.completion)
    }
}

struct Chat {
    session_id: String,
    cwd: String,
    project: PathBuf,
    parent: Option<String>,
    last_ms: Option<i64>,
    totals: Totals,
}

enum Scan {
    Done,
    /// A bound stopped the scan; what was read so far still counts.
    Stopped,
}

/// One line, reusing `line`. `None` at the end of the file; the flag says the line was too long to
/// keep, in which case its text is not in `line`.
pub(super) fn next_line(
    reader: &mut impl BufRead,
    line: &mut Vec<u8>,
) -> std::io::Result<Option<(usize, bool)>> {
    line.clear();
    let mut consumed = 0usize;
    let mut oversized = false;
    loop {
        let buffer = reader.fill_buf()?;
        if buffer.is_empty() {
            return Ok((consumed > 0).then_some((consumed, oversized)));
        }
        let newline = buffer.iter().position(|byte| *byte == b'\n');
        let take = newline.map_or(buffer.len(), |index| index + 1);
        if !oversized {
            if line.len() + take > MAX_LINE {
                oversized = true;
                line.clear();
            } else {
                line.extend_from_slice(&buffer[..take]);
            }
        }
        reader.consume(take);
        consumed += take;
        if newline.is_some() {
            return Ok(Some((consumed, oversized)));
        }
    }
}

fn may_be_usage(line: &[u8]) -> bool {
    line.windows(NEEDLE.len()).any(|window| window == NEEDLE)
}

/// Every model request of one journal, in the order first seen, and whether a bound stopped it.
fn read_journal(
    journal: &Path,
    read_bytes: &mut u64,
    limits: &Limits,
    deadline: Instant,
) -> (Vec<(Option<String>, Request)>, Scan) {
    let mut order: Vec<(Option<String>, Request)> = Vec::new();
    let mut by_id: HashMap<String, usize> = HashMap::new();
    let Ok(file) = std::fs::File::open(journal) else {
        return (order, Scan::Done);
    };
    let mut reader = BufReader::with_capacity(READ_BUFFER, file);
    let mut line = Vec::new();
    let mut until_clock = CLOCK_EVERY_LINES;
    loop {
        until_clock -= 1;
        if until_clock == 0 {
            until_clock = CLOCK_EVERY_LINES;
            if Instant::now() >= deadline {
                return (order, Scan::Stopped);
            }
        }
        let (consumed, oversized) = match next_line(&mut reader, &mut line) {
            Ok(Some(read)) => read,
            // A journal that cannot be read to its end still reports what it held.
            Ok(None) | Err(_) => return (order, Scan::Done),
        };
        *read_bytes = read_bytes.saturating_add(consumed as u64);
        if *read_bytes > limits.max_bytes {
            return (order, Scan::Stopped);
        }
        if oversized || !may_be_usage(&line) {
            continue;
        }
        let Ok(record) = serde_json::from_slice::<Line>(&line) else {
            continue;
        };
        if record.event.kind.as_deref() != Some("usage") {
            continue;
        }
        let Some(usage) = record.event.usage else {
            continue;
        };
        let at_ms = record.timestamp.as_deref().and_then(time::millis_from_iso);
        let slot = match record.event.request_id {
            Some(id) => *by_id.entry(id.clone()).or_insert_with(|| {
                order.push((Some(id), Request::default()));
                order.len() - 1
            }),
            None => {
                order.push((None, Request::default()));
                order.len() - 1
            }
        };
        order[slot].1.observe(&usage, at_ms);
    }
}

/// The session folders of `projects`, oldest first, with what the metadata says about each.
fn sessions_oldest_first(projects: &[PathBuf]) -> Vec<(PathBuf, String, PathBuf, Value)> {
    let mut sessions = Vec::new();
    for project in projects {
        for (id, journal) in search::sessions_in(project) {
            let metadata: Value = std::fs::read(project.join(&id).join("metadata.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or(Value::Null);
            sessions.push((project.clone(), id, journal, metadata));
        }
    }
    sessions.sort_by_key(|(_, id, _, metadata)| {
        (
            metadata["createdAt"]
                .as_str()
                .and_then(time::millis_from_iso)
                .unwrap_or(i64::MAX),
            id.clone(),
        )
    });
    sessions
}

/// `GET_NATIVE_USAGE`: tokens per chat and per local day. `working_dir` limits it to one project.
pub(crate) fn report(
    store: &Store,
    working_dir: Option<&str>,
    utc_offset_minutes: i64,
    limits: &Limits,
) -> Result<Value, String> {
    let projects = match working_dir {
        Some(cwd) => vec![store.project_directory(cwd)?],
        None => store.project_directories()?,
    }
    .into_iter()
    .filter(|project| search::is_plain(project) && project.is_dir())
    .collect::<Vec<_>>();
    let offset_ms =
        utc_offset_minutes.clamp(-MINUTES_IN_FOURTEEN_HOURS, MINUTES_IN_FOURTEEN_HOURS) * 60_000;

    let deadline = Instant::now() + limits.budget;
    let mut seen = HashSet::<String>::new();
    let mut days = BTreeMap::<String, Totals>::new();
    let mut chats = Vec::<Chat>::new();
    let mut totals = Totals::default();
    let (mut read_bytes, mut scanned_files, mut truncated) = (0u64, 0u64, false);
    for (project, id, journal, metadata) in sessions_oldest_first(&projects) {
        if Instant::now() >= deadline {
            truncated = true;
            break;
        }
        let (requests, scan) = read_journal(&journal, &mut read_bytes, limits, deadline);
        scanned_files += 1;
        let mut chat = Chat {
            session_id: id,
            cwd: metadata["cwd"].as_str().unwrap_or_default().to_owned(),
            project,
            parent: metadata["delegation"]["rootSessionId"]
                .as_str()
                .map(str::to_owned),
            last_ms: None,
            totals: Totals::default(),
        };
        for (request_id, request) in &requests {
            if request_id.as_ref().is_some_and(|id| seen.contains(id)) {
                continue;
            }
            chat.totals.add(request);
            totals.add(request);
            chat.last_ms = chat.last_ms.max(request.at_ms);
            if let Some(at_ms) = request.at_ms {
                let day = time::iso_from_millis(at_ms + offset_ms)[..10].to_owned();
                days.entry(day).or_default().add(request);
            }
        }
        seen.extend(requests.into_iter().filter_map(|(id, _)| id));
        if chat.totals.requests > 0 {
            chats.push(chat);
        }
        if matches!(scan, Scan::Stopped) {
            truncated = true;
            break;
        }
    }

    // Biggest first: the chat worth looking at is the one that spent the most.
    chats.sort_by(|a, b| {
        b.totals
            .weight()
            .cmp(&a.totals.weight())
            .then_with(|| a.session_id.cmp(&b.session_id))
    });
    let chats_omitted = chats.len().saturating_sub(limits.max_chats);
    chats.truncate(limits.max_chats);
    let days_omitted = days.len().saturating_sub(limits.max_days);
    let day_rows = days
        .iter()
        .rev()
        .take(limits.max_days)
        .map(|(day, day_totals)| {
            let mut row = json!({ "day": day });
            day_totals.write(&mut row);
            row
        })
        .collect::<Vec<_>>();
    let chat_rows = chats
        .iter()
        .map(|chat| {
            let mut row = json!({
                "sessionId": chat.session_id,
                "cwd": chat.cwd,
                "title": search::title_of(&chat.project, &chat.session_id),
                "parentSessionId": chat.parent,
                "lastTimestamp": chat.last_ms.map(time::iso_from_millis),
            });
            chat.totals.write(&mut row);
            row
        })
        .collect::<Vec<_>>();
    let mut total_row = json!({});
    totals.write(&mut total_row);
    Ok(json!({
        "status": "ok",
        "totals": total_row,
        "chats": chat_rows,
        "days": day_rows,
        "truncated": truncated,
        "scannedFiles": scanned_files,
        "scannedBytes": read_bytes,
        "chatsOmitted": chats_omitted,
        "daysOmitted": days_omitted,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Paths;
    use std::io::Write;

    struct Fixture {
        _home: tempfile::TempDir,
        _project: tempfile::TempDir,
        cwd: String,
        store: Store,
    }

    fn fixture() -> Fixture {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_string_lossy().into_owned();
        let store = Store::new(&Paths::new(home.path()));
        Fixture {
            _home: home,
            _project: project,
            cwd,
            store,
        }
    }

    /// Writes the lines as the journal holds them, so the timestamps are the test's own.
    fn journal(fixture: &Fixture, id: &str, created_at: &str, lines: &[String]) -> PathBuf {
        let dir = fixture.store.directory(&fixture.cwd, id).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("metadata.json"),
            json!({"cwd": fixture.cwd, "createdAt": created_at}).to_string(),
        )
        .unwrap();
        let path = dir.join("journal.jsonl");
        let mut file = std::fs::File::create(&path).unwrap();
        for line in lines {
            writeln!(file, "{line}").unwrap();
        }
        path
    }

    fn usage(request: &str, at: &str, usage: Value) -> String {
        json!({"seq":1,"timestamp":at,"event":{"type":"usage","requestId":request,"usage":usage}})
            .to_string()
    }

    fn run(fixture: &Fixture) -> Value {
        report(&fixture.store, Some(&fixture.cwd), 0, &Limits::default()).unwrap()
    }

    #[test]
    fn the_last_frame_of_a_request_wins_and_cached_tokens_are_counted() {
        let fixture = fixture();
        journal(
            &fixture,
            "chat",
            "2026-11-01T00:00:00.000Z",
            &[
                usage(
                    "r1",
                    "2026-11-01T10:00:00.000Z",
                    json!({"prompt_tokens":100,"completion_tokens":1,"cache_read_input_tokens":60}),
                ),
                usage(
                    "r1",
                    "2026-11-01T10:00:05.000Z",
                    json!({"prompt_tokens":100,"completion_tokens":40,"cache_read_input_tokens":60}),
                ),
                usage(
                    "r2",
                    "2026-11-02T10:00:00.000Z",
                    json!({"prompt_tokens":10,"completion_tokens":5,"prompt_tokens_details":{"cached_tokens":2}}),
                ),
                json!({"event":{"type":"tool_output","text":"mentions usage"}}).to_string(),
            ],
        );
        let answer = run(&fixture);
        assert_eq!(answer["totals"]["requests"], 2);
        assert_eq!(answer["totals"]["promptTokens"], 110);
        assert_eq!(answer["totals"]["completionTokens"], 45);
        assert_eq!(answer["totals"]["cachedPromptTokens"], 62);
        assert_eq!(answer["totals"]["cacheReported"], 2);
        let days = answer["days"].as_array().unwrap();
        assert_eq!(days.len(), 2);
        assert_eq!(days[0]["day"], "2026-11-02");
        assert_eq!(days[1]["day"], "2026-11-01");
        assert_eq!(days[1]["completionTokens"], 40);
        let chat = &answer["chats"][0];
        assert_eq!(chat["sessionId"], "chat");
        assert_eq!(chat["requests"], 2);
        assert_eq!(chat["lastTimestamp"], "2026-11-02T10:00:00.000Z");
        assert_eq!(answer["truncated"], false);
    }

    #[test]
    fn a_provider_that_reports_no_cache_is_not_a_cache_that_missed() {
        let fixture = fixture();
        journal(
            &fixture,
            "chat",
            "2026-11-01T00:00:00.000Z",
            &[usage(
                "r1",
                "2026-11-01T10:00:00.000Z",
                json!({"prompt_tokens":10,"completion_tokens":5}),
            )],
        );
        let answer = run(&fixture);
        assert_eq!(answer["totals"]["cachedPromptTokens"], 0);
        assert_eq!(answer["totals"]["cacheReported"], 0);
    }

    #[test]
    fn a_day_is_the_users_own_day() {
        let fixture = fixture();
        journal(
            &fixture,
            "chat",
            "2026-11-01T00:00:00.000Z",
            &[usage(
                "r1",
                "2026-11-01T22:30:00.000Z",
                json!({"prompt_tokens":1,"completion_tokens":1}),
            )],
        );
        let east = report(&fixture.store, Some(&fixture.cwd), 180, &Limits::default()).unwrap();
        assert_eq!(east["days"][0]["day"], "2026-11-02");
        let west = report(&fixture.store, Some(&fixture.cwd), -300, &Limits::default()).unwrap();
        assert_eq!(west["days"][0]["day"], "2026-11-01");
    }

    #[test]
    fn a_branch_does_not_count_what_it_copied_from_its_source() {
        let fixture = fixture();
        let copied = usage(
            "r1",
            "2026-11-01T10:00:00.000Z",
            json!({"prompt_tokens":100,"completion_tokens":10}),
        );
        // The branch sorts first by id, so only the age of the chats can get this right.
        journal(
            &fixture,
            "a-branch",
            "2026-11-02T00:00:00.000Z",
            &[
                copied.clone(),
                usage(
                    "r2",
                    "2026-11-02T10:00:00.000Z",
                    json!({"prompt_tokens":7,"completion_tokens":3}),
                ),
            ],
        );
        journal(&fixture, "z-source", "2026-11-01T00:00:00.000Z", &[copied]);
        let answer = run(&fixture);
        assert_eq!(answer["totals"]["requests"], 2);
        assert_eq!(answer["totals"]["promptTokens"], 107);
        let chats = answer["chats"].as_array().unwrap();
        let of = |id: &str| chats.iter().find(|chat| chat["sessionId"] == id).unwrap();
        assert_eq!(of("z-source")["promptTokens"], 100);
        assert_eq!(of("a-branch")["promptTokens"], 7);
    }

    #[test]
    fn broken_and_oversized_lines_are_passed_over_and_the_journal_is_untouched() {
        let fixture = fixture();
        let path = journal(
            &fixture,
            "chat",
            "2026-11-01T00:00:00.000Z",
            &[
                r#"{"event":{"type":"usage","usage":"#.to_owned(),
                format!(
                    r#"{{"event":{{"type":"usage","usage":{{"prompt_tokens":999}},"pad":"{}"}}}}"#,
                    "x".repeat(MAX_LINE)
                ),
                r#"{"event":"not an object","usage":1,"x":"usage"}"#.to_owned(),
                usage(
                    "r1",
                    "2026-11-01T10:00:00.000Z",
                    json!({"prompt_tokens":3,"completion_tokens":2}),
                ),
            ],
        );
        let before = std::fs::read(&path).unwrap();
        let answer = run(&fixture);
        assert_eq!(answer["totals"]["requests"], 1);
        assert_eq!(answer["totals"]["promptTokens"], 3);
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn the_byte_bound_stops_the_scan_and_says_so() {
        let fixture = fixture();
        journal(
            &fixture,
            "chat",
            "2026-11-01T00:00:00.000Z",
            &[
                usage(
                    "r1",
                    "2026-11-01T10:00:00.000Z",
                    json!({"prompt_tokens":3,"completion_tokens":2}),
                ),
                usage(
                    "r2",
                    "2026-11-01T10:00:00.000Z",
                    json!({"prompt_tokens":3,"completion_tokens":2}),
                ),
            ],
        );
        let limits = Limits {
            max_bytes: 150,
            ..Limits::default()
        };
        let answer = report(&fixture.store, Some(&fixture.cwd), 0, &limits).unwrap();
        assert_eq!(answer["truncated"], true);
        assert_eq!(answer["totals"]["requests"], 1);
    }

    #[test]
    fn the_time_bound_stops_the_scan_and_says_so() {
        let fixture = fixture();
        journal(
            &fixture,
            "chat",
            "2026-11-01T00:00:00.000Z",
            &[usage(
                "r1",
                "2026-11-01T10:00:00.000Z",
                json!({"prompt_tokens":3,"completion_tokens":2}),
            )],
        );
        let limits = Limits {
            budget: Duration::ZERO,
            ..Limits::default()
        };
        let answer = report(&fixture.store, Some(&fixture.cwd), 0, &limits).unwrap();
        assert_eq!(answer["truncated"], true);
        assert_eq!(answer["totals"]["requests"], 0);
    }

    #[test]
    fn the_rows_are_bounded_biggest_chat_and_newest_day_first() {
        let fixture = fixture();
        for (id, tokens, day) in [("small", 1, "01"), ("big", 50, "02"), ("mid", 9, "03")] {
            journal(
                &fixture,
                id,
                "2026-11-01T00:00:00.000Z",
                &[usage(
                    id,
                    &format!("2026-11-{day}T10:00:00.000Z"),
                    json!({"prompt_tokens":tokens,"completion_tokens":0}),
                )],
            );
        }
        let limits = Limits {
            max_chats: 2,
            max_days: 1,
            ..Limits::default()
        };
        let answer = report(&fixture.store, Some(&fixture.cwd), 0, &limits).unwrap();
        let chats = answer["chats"].as_array().unwrap();
        assert_eq!(chats.len(), 2);
        assert_eq!(chats[0]["sessionId"], "big");
        assert_eq!(chats[1]["sessionId"], "mid");
        assert_eq!(answer["chatsOmitted"], 1);
        assert_eq!(answer["days"].as_array().unwrap().len(), 1);
        assert_eq!(answer["days"][0]["day"], "2026-11-03");
        assert_eq!(answer["daysOmitted"], 2);
        // The totals are of everything read, not of the rows that fit.
        assert_eq!(answer["totals"]["promptTokens"], 60);
    }

    #[test]
    fn a_child_chat_names_its_parent_and_every_project_is_read_without_a_folder() {
        let fixture = fixture();
        journal(
            &fixture,
            "child",
            "2026-11-01T00:00:00.000Z",
            &[usage(
                "r1",
                "2026-11-01T10:00:00.000Z",
                json!({"prompt_tokens":3,"completion_tokens":2}),
            )],
        );
        let dir = fixture.store.directory(&fixture.cwd, "child").unwrap();
        std::fs::write(
            dir.join("metadata.json"),
            json!({"cwd":fixture.cwd,"createdAt":"2026-11-01T00:00:00.000Z","delegation":{"rootSessionId":"root"}}).to_string(),
        )
        .unwrap();
        let answer = report(&fixture.store, None, 0, &Limits::default()).unwrap();
        assert_eq!(answer["chats"][0]["parentSessionId"], "root");
        assert_eq!(answer["scannedFiles"], 1);
    }

    #[test]
    fn a_project_with_no_chats_reports_nothing_rather_than_failing() {
        let fixture = fixture();
        let answer = run(&fixture);
        assert_eq!(answer["totals"]["requests"], 0);
        assert_eq!(answer["chats"].as_array().unwrap().len(), 0);
    }
}
