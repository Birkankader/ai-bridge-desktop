//! A journal one page at a time. A chat that ran for days has a file of hundreds of MB, and opening it
//! must not cost all of them. A page is a byte range of whole lines, cut only where a turn starts, so it
//! projects on its own; no record in it is edited. `Store::read` stays complete and is what running a
//! turn, compaction and the other readers of the whole conversation use.
use super::{parse_lines, parse_records, tail_hash, Store, INDEX_TAIL};
use serde::de::IgnoredAny;
use serde_json::Value;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

/// How many bytes of records a page holds, unless its one turn is bigger: a turn always comes whole.
const PAGE_BYTES: u64 = 1024 * 1024;
const PAGES_SCHEMA: u8 = 1;
const PAGES_FILE: &str = "journal-pages.json";
const READ_FAILED: &str = "Native conversation could not be read.";

/// What [`Store::read_page`] found.
pub struct JournalPage {
    pub records: Vec<Value>,
    /// Records from before this page that what the chat shows now still folds from: see
    /// [`Pages::earlier`]. Whole and unedited, and empty on an older page: those rows are on screen.
    pub earlier: Vec<Value>,
    /// Whether older turns exist before this page.
    pub has_more: bool,
}

/// One line of the journal: where it starts and how many bytes it has, its line end included.
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Span(u64, u64);

/// A `turn_started` line and its `seq`.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct TurnStart(Span, u64);

/// The first and the newest record of one delegating run that hold its whole task group.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct TaskRun {
    run: String,
    first: Span,
    last: Span,
}

/// Just enough of a line to place it, read without keeping the provider's frames.
#[derive(serde::Deserialize)]
struct Head {
    #[serde(default)]
    seq: u64,
    #[serde(rename = "runId", default)]
    run_id: String,
    event: HeadEvent,
}
#[derive(serde::Deserialize)]
struct HeadEvent {
    #[serde(rename = "type")]
    kind: String,
    group: Option<IgnoredAny>,
}

/// Rebuildable map of a journal, next to it. The journal stays authoritative: this is accepted only while
/// the bytes it was built from are still the start of the file, and only the lines added since are read.
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pages {
    schema_version: u8,
    /// How far the map has read: always the end of a complete line.
    journal_bytes: u64,
    tail_sha256: String,
    turns: Vec<TurnStart>,
    /// The newest `goal_set` and the newest `goal_updated` after it.
    goal: Vec<Span>,
    plan: Option<Span>,
    /// The safety notices `NativeMcpNotices` shows however old they are.
    notices: Vec<Span>,
    /// Every `delegation_*` record.
    delegation: Vec<Span>,
    task_runs: Vec<TaskRun>,
}

impl Pages {
    fn load(dir: &Path, file: &File, len: u64) -> Option<Self> {
        let pages: Self =
            serde_json::from_slice(&std::fs::read(dir.join(PAGES_FILE)).ok()?).ok()?;
        if pages.schema_version != PAGES_SCHEMA || pages.journal_bytes > len {
            return None;
        }
        (tail_of(file, pages.journal_bytes).ok()? == pages.tail_sha256).then_some(pages)
    }
    fn save(&self, dir: &Path) {
        let Ok(bytes) = serde_json::to_vec(self) else {
            return;
        };
        let temp = dir.join(".journal-pages.json.tmp");
        if std::fs::write(&temp, bytes).is_ok() {
            let _ = std::fs::rename(&temp, dir.join(PAGES_FILE));
        }
    }
    /// Read the lines this map has not seen. A half-written last line waits until it is complete, and
    /// one that cannot be read is left out, the same way `parse_records` leaves it out.
    fn scan(&mut self, file: &File) -> std::io::Result<()> {
        let mut source = file;
        source.seek(SeekFrom::Start(self.journal_bytes))?;
        let mut reader = BufReader::with_capacity(1 << 20, source);
        let mut line = Vec::new();
        loop {
            line.clear();
            let read = reader.read_until(b'\n', &mut line)?;
            if read == 0 || line.last() != Some(&b'\n') {
                break;
            }
            if let Ok(head) = serde_json::from_slice::<Head>(&line) {
                self.note(Span(self.journal_bytes, read as u64), head);
            }
            self.journal_bytes += read as u64;
        }
        self.schema_version = PAGES_SCHEMA;
        self.tail_sha256 = tail_of(file, self.journal_bytes)?;
        Ok(())
    }
    fn note(&mut self, span: Span, head: Head) {
        let kind = head.event.kind.as_str();
        match kind {
            "turn_started" => self.turns.push(TurnStart(span, head.seq)),
            "goal_set" => self.goal = vec![span],
            "goal_updated" => {
                self.goal.truncate(1);
                self.goal.push(span);
            }
            "plan_updated" => self.plan = Some(span),
            "mcp_uncertain"
            | "delegation_child_notice"
            | "delegation_recovered_results"
            | "delegation_effect_uncertain"
            | "delegation_uncertain" => self.notices.push(span),
            _ => {}
        }
        if !kind.starts_with("delegation_") {
            return;
        }
        self.delegation.push(span);
        if head.event.group.is_some() {
            match self
                .task_runs
                .iter_mut()
                .rev()
                .find(|r| r.run == head.run_id)
            {
                Some(run) => run.last = span,
                None => self.task_runs.push(TaskRun {
                    run: head.run_id,
                    first: span,
                    last: span,
                }),
            }
        }
    }
    /// Where the page that ends at `end` starts: as many newest whole turns as fit, and at least one.
    /// The oldest turn takes whatever came before it, such as `session_started`.
    fn page_start(&self, end: u64) -> u64 {
        let newest = self.turns.partition_point(|turn| turn.0 .0 < end);
        let Some(mut first) = newest.checked_sub(1) else {
            return 0;
        };
        while first > 0 && end - self.turns[first - 1].0 .0 <= PAGE_BYTES {
            first -= 1;
        }
        if first == 0 {
            0
        } else {
            self.turns[first].0 .0
        }
    }
    /// The end of the page before the record `seq`: where the turn at or after it starts.
    fn end_before(&self, seq: u64) -> u64 {
        let at = self.turns.partition_point(|turn| turn.1 < seq);
        self.turns
            .get(at)
            .map_or(self.journal_bytes, |turn| turn.0 .0)
    }
    /// What the client folds out of the journal for the chat as it is now, when it lies before `start`:
    /// the goal line, the plan, the safety notices and which delegating runs the task panel lists. A
    /// file's edits are not among them: they carry whole texts and only describe the turns on screen.
    fn earlier(&self, start: u64) -> Vec<Span> {
        let mut spans: Vec<Span> = self
            .goal
            .iter()
            .chain(&self.plan)
            .chain(&self.notices)
            .copied()
            .chain(self.task_runs.iter().flat_map(|run| [run.first, run.last]))
            .filter(|span| span.0 < start)
            .collect();
        spans.sort_by_key(|span| span.0);
        spans.dedup();
        spans
    }
}

fn tail_of(file: &File, end: u64) -> std::io::Result<String> {
    let start = end.saturating_sub(INDEX_TAIL as u64);
    Ok(tail_hash(&read_range(file, start, end)?))
}
fn read_range(file: &File, start: u64, end: u64) -> std::io::Result<Vec<u8>> {
    let mut source = file;
    source.seek(SeekFrom::Start(start))?;
    let mut bytes = vec![0; end.saturating_sub(start) as usize];
    source.read_exact(&mut bytes)?;
    Ok(bytes)
}
/// The records of these lines. A line that cannot be read is left out.
fn read_spans(file: &File, spans: &[Span], id: &str) -> Result<Vec<Value>, String> {
    let mut records = Vec::with_capacity(spans.len());
    for span in spans {
        let line = read_range(file, span.0, span.0 + span.1).map_err(|_| READ_FAILED)?;
        match serde_json::from_slice(&line) {
            Ok(record) => records.push(record),
            Err(_) => tracing::warn!(session = id, offset = span.0, "native journal line changed"),
        }
    }
    Ok(records)
}
/// The records of a range of whole lines. `context::validate` needs the whole chain, so it does not run.
fn read_records(file: &File, start: u64, end: u64, id: &str) -> Result<Vec<Value>, String> {
    let bytes = read_range(file, start, end).map_err(|_| READ_FAILED)?;
    let (records, skipped) = parse_lines(&bytes);
    if skipped > 0 {
        tracing::warn!(
            session = id,
            skipped,
            "native journal lines could not be read"
        );
    }
    Ok(records)
}

/// Drop the map of a journal whose lines moved; the next read builds it again.
pub(super) fn forget(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(PAGES_FILE));
}

/// The journal open for reading with its map brought up to date.
fn open_pages(dir: &Path) -> Result<(Pages, File), String> {
    let file = File::open(dir.join("journal.jsonl")).map_err(|_| READ_FAILED)?;
    let len = file.metadata().map_err(|_| READ_FAILED)?.len();
    let mut pages = Pages::load(dir, &file, len).unwrap_or_default();
    let known = pages.journal_bytes;
    pages.scan(&file).map_err(|_| READ_FAILED)?;
    if known != pages.journal_bytes {
        pages.save(dir);
    }
    Ok((pages, file))
}

impl Store {
    /// A journal that fits in one page is read and validated whole, and has no map.
    fn fits_one_page(&self, dir: &Path) -> Result<bool, String> {
        let meta = std::fs::metadata(dir.join("journal.jsonl")).map_err(|_| READ_FAILED)?;
        Ok(meta.len() <= PAGE_BYTES)
    }
    /// The newest page of a chat, or with `before_seq` the page that ends before that record, which is
    /// the first record of a page already sent.
    pub fn read_page(
        &self,
        cwd: &str,
        id: &str,
        before_seq: Option<u64>,
    ) -> Result<JournalPage, String> {
        let dir = self.directory(cwd, id)?;
        if before_seq.is_none() && self.fits_one_page(&dir)? {
            return Ok(JournalPage {
                records: self.read(cwd, id)?,
                earlier: Vec::new(),
                has_more: false,
            });
        }
        let (pages, file) = open_pages(&dir)?;
        let end = before_seq.map_or(pages.journal_bytes, |seq| pages.end_before(seq));
        let start = pages.page_start(end);
        if before_seq.is_none() && start == 0 {
            // One turn is the whole chat, so this is every record, validated like any complete read.
            let bytes = read_range(&file, 0, end).map_err(|_| READ_FAILED)?;
            return Ok(JournalPage {
                records: parse_records(&bytes, id)?,
                earlier: Vec::new(),
                has_more: false,
            });
        }
        Ok(JournalPage {
            records: read_records(&file, start, end, id)?,
            earlier: match before_seq {
                Some(_) => Vec::new(),
                None => read_spans(&file, &pages.earlier(start), id)?,
            },
            has_more: start > 0,
        })
    }
    /// Every `delegation_*` record of a chat, in order, for what only asks about its tasks. A journal
    /// that fits in one page answers with all its records, so callers still pick by type.
    pub fn read_delegation(&self, cwd: &str, id: &str) -> Result<Vec<Value>, String> {
        let dir = self.directory(cwd, id)?;
        if let Some(records) = self.kept_delegation(&dir) {
            return Ok(records);
        }
        if self.fits_one_page(&dir)? {
            return self.read(cwd, id);
        }
        let (pages, file) = open_pages(&dir)?;
        read_spans(&file, &pages.delegation, id)
    }
    /// Every record of the turn of one delegating run: a run is one turn, so what it sent the provider
    /// lies between its `turn_started` and the next. Callers still pick by `runId`.
    pub fn read_task_run(&self, cwd: &str, id: &str, run: &str) -> Result<Vec<Value>, String> {
        let dir = self.directory(cwd, id)?;
        if self.fits_one_page(&dir)? {
            return self.read(cwd, id);
        }
        let (pages, file) = open_pages(&dir)?;
        let Some(found) = pages.task_runs.iter().find(|task_run| task_run.run == run) else {
            return Ok(Vec::new());
        };
        let next = pages
            .turns
            .partition_point(|turn| turn.0 .0 <= found.first.0);
        let start = next.checked_sub(1).map_or(0, |at| pages.turns[at].0 .0);
        let end = pages
            .turns
            .get(next)
            .map_or(pages.journal_bytes, |turn| turn.0 .0);
        read_records(&file, start, end, id)
    }
    /// Every `turn_started` record of a chat, in order: what the up arrow offers. A journal that fits in
    /// one page answers with all its records, so callers still pick by type.
    pub fn read_turn_starts(&self, cwd: &str, id: &str) -> Result<Vec<Value>, String> {
        let dir = self.directory(cwd, id)?;
        if self.fits_one_page(&dir)? {
            return self.read(cwd, id);
        }
        let (pages, file) = open_pages(&dir)?;
        let spans: Vec<Span> = pages.turns.iter().map(|turn| turn.0).collect();
        read_spans(&file, &spans, id)
    }
    /// The newest `limit` `turn_started` records of a chat, in order, and how many older turns there are.
    /// A chat that ran for days has thousands of turns: only the ones asked for are read from the disk.
    pub fn read_newest_turn_starts(
        &self,
        cwd: &str,
        id: &str,
        limit: usize,
    ) -> Result<(Vec<Value>, usize), String> {
        let dir = self.directory(cwd, id)?;
        if self.fits_one_page(&dir)? {
            let starts: Vec<Value> = self
                .read(cwd, id)?
                .into_iter()
                .filter(|record| record["event"]["type"] == "turn_started")
                .collect();
            let omitted = starts.len().saturating_sub(limit);
            return Ok((starts.into_iter().skip(omitted).collect(), omitted));
        }
        let (pages, file) = open_pages(&dir)?;
        let omitted = pages.turns.len().saturating_sub(limit);
        let spans: Vec<Span> = pages.turns[omitted..].iter().map(|turn| turn.0).collect();
        Ok((read_spans(&file, &spans, id)?, omitted))
    }
    /// The byte range of the turn that starts at record `turn_seq`, up to the next turn, as whole lines,
    /// with the journal open for reading; `None` when the map knows no turn that starts there. A journal
    /// that fits in one page has no map: it comes back whole, and the caller finds the turn by its
    /// `seq` and keeps to its `runId`. The turn inspector reads it line by line.
    pub fn turn_range(
        &self,
        cwd: &str,
        id: &str,
        turn_seq: u64,
    ) -> Result<Option<(File, u64, u64)>, String> {
        let dir = self.directory(cwd, id)?;
        if self.fits_one_page(&dir)? {
            let file = File::open(dir.join("journal.jsonl")).map_err(|_| READ_FAILED)?;
            let len = file.metadata().map_err(|_| READ_FAILED)?.len();
            return Ok(Some((file, 0, len)));
        }
        let (pages, file) = open_pages(&dir)?;
        let at = pages.turns.partition_point(|turn| turn.1 < turn_seq);
        let Some(start) = pages.turns.get(at).filter(|turn| turn.1 == turn_seq) else {
            return Ok(None);
        };
        let end = pages
            .turns
            .get(at + 1)
            .map_or(pages.journal_bytes, |turn| turn.0 .0);
        Ok(Some((file, start.0 .0, end)))
    }
    /// The records of the turn that starts at `turn_seq` whose `seq` is in `seqs`, whole and unedited,
    /// in journal order. The turn is read line by line and only a wanted line is kept, so a turn of
    /// hundreds of MB costs a read, not the memory; the read stops after the highest `seq` asked for.
    pub fn read_turn_records(
        &self,
        cwd: &str,
        id: &str,
        turn_seq: u64,
        seqs: &[u64],
    ) -> Result<Vec<Value>, String> {
        let Some((file, start, end)) = self.turn_range(cwd, id, turn_seq)? else {
            return Err("This turn was not found.".into());
        };
        let Some(last) = seqs.iter().max().map(|last| (*last).max(turn_seq)) else {
            return Ok(Vec::new());
        };
        let mut source = &file;
        source
            .seek(SeekFrom::Start(start))
            .map_err(|_| READ_FAILED)?;
        let mut reader = BufReader::with_capacity(1 << 20, source.take(end.saturating_sub(start)));
        let mut records = Vec::new();
        let mut line = Vec::new();
        let mut found = false;
        loop {
            line.clear();
            let read = reader
                .read_until(b'\n', &mut line)
                .map_err(|_| READ_FAILED)?;
            if read == 0 || line.last() != Some(&b'\n') {
                break;
            }
            let Ok(head) = serde_json::from_slice::<SeqOnly>(&line) else {
                continue;
            };
            found |= head.seq == turn_seq && head.event.kind == "turn_started";
            // The next turn begins here: a journal without a map runs on into it.
            if found && head.seq != turn_seq && head.event.kind == "turn_started" {
                break;
            }
            if head.seq > last {
                break;
            }
            // A journal without a map is read whole: what lies before the turn is not its.
            if head.seq >= turn_seq && seqs.contains(&head.seq) {
                if let Ok(record) = serde_json::from_slice::<Value>(&line) {
                    records.push(record);
                }
            }
        }
        if !found {
            return Err("This turn was not found.".into());
        }
        Ok(records)
    }
}

/// Just the place of a line in the journal.
#[derive(serde::Deserialize)]
struct SeqOnly {
    seq: u64,
    event: SeqEvent,
}
#[derive(serde::Deserialize)]
struct SeqEvent {
    #[serde(rename = "type")]
    kind: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Paths;
    use serde_json::json;

    struct Rig {
        _home: tempfile::TempDir,
        project: tempfile::TempDir,
        store: Store,
    }
    impl Rig {
        fn new() -> Self {
            let home = tempfile::tempdir().unwrap();
            let store = Store::new(&Paths::new(home.path()));
            Self {
                _home: home,
                project: tempfile::tempdir().unwrap(),
                store,
            }
        }
        fn cwd(&self) -> &str {
            self.project.path().to_str().unwrap()
        }
        /// A chat of `turns` turns, each with `bytes` of streamed text.
        fn chat(&self, id: &str, turns: usize, bytes: usize) -> std::path::PathBuf {
            let mut journal = self.store.open(self.cwd(), id).unwrap();
            let text = "x".repeat(bytes);
            for turn in 0..turns {
                let run = format!("run-{turn}");
                journal
                    .append(
                        &run,
                        json!({"type":"turn_started","messageId":format!("u{turn}"),"content":"go"}),
                        None,
                    )
                    .unwrap();
                journal
                    .append(
                        &run,
                        json!({"type":"text_delta","messageId":format!("a{turn}"),"text":text}),
                        Some(json!({"raw":{"frame":turn}})),
                    )
                    .unwrap();
                journal
                    .append(
                        &run,
                        json!({"type":"turn_ended","status":"completed"}),
                        None,
                    )
                    .unwrap();
            }
            journal.dir.clone()
        }
    }
    /// Every page, newest first, by the cursor the handler gives the client.
    fn pages_back(rig: &Rig, id: &str) -> Vec<JournalPage> {
        let mut pages = vec![rig.store.read_page(rig.cwd(), id, None).unwrap()];
        while pages.last().unwrap().has_more {
            let cursor = pages.last().unwrap().records[0]["seq"].as_u64().unwrap();
            pages.push(rig.store.read_page(rig.cwd(), id, Some(cursor)).unwrap());
        }
        pages
    }

    #[test]
    fn paging_back_reaches_every_record_once_and_in_order() {
        let rig = Rig::new();
        // About 3.1 MiB in 200 turns of 16 KiB.
        rig.chat("long", 200, 16 * 1024);
        let all = rig.store.read(rig.cwd(), "long").unwrap();
        let pages = pages_back(&rig, "long");

        let first = &pages[0];
        let bytes: usize = first.records.iter().map(|r| r.to_string().len() + 1).sum();
        assert!(first.has_more);
        assert!(
            bytes <= PAGE_BYTES as usize,
            "a first page of {bytes} bytes"
        );
        assert!(
            bytes > PAGE_BYTES as usize / 2,
            "a first page of {bytes} bytes"
        );
        assert!(pages.len() > 2);

        // Each page starts on a turn, and records come back as they were written.
        for page in &pages {
            assert_eq!(page.records[0]["event"]["type"], "turn_started");
        }
        let joined: Vec<Value> = pages
            .iter()
            .rev()
            .flat_map(|page| page.records.clone())
            .collect();
        assert_eq!(joined, all);
        assert!(!pages.last().unwrap().has_more);
    }

    #[test]
    fn a_last_turn_bigger_than_a_page_still_comes_whole() {
        let rig = Rig::new();
        rig.chat("big", 3, 1024);
        let mut journal = rig.store.open(rig.cwd(), "big").unwrap();
        journal
            .append(
                "huge",
                json!({"type":"turn_started","messageId":"h","content":"go"}),
                None,
            )
            .unwrap();
        for _ in 0..3 {
            let text = "y".repeat(1024 * 1024);
            journal
                .append(
                    "huge",
                    json!({"type":"text_delta","messageId":"b","text":text}),
                    None,
                )
                .unwrap();
        }
        journal
            .append(
                "huge",
                json!({"type":"permission_requested","requestId":"p"}),
                None,
            )
            .unwrap();
        drop(journal);
        let page = rig.store.read_page(rig.cwd(), "big", None).unwrap();
        assert_eq!(page.records.len(), 5);
        assert_eq!(page.records[0]["event"]["messageId"], "h");
        assert_eq!(page.records[4]["event"]["requestId"], "p");
        assert!(page.has_more);
        let older = rig
            .store
            .read_page(rig.cwd(), "big", page.records[0]["seq"].as_u64())
            .unwrap();
        assert_eq!(older.records.len(), 9);
        assert!(!older.has_more);
    }

    #[test]
    fn a_short_chat_is_one_validated_page_with_no_map() {
        let rig = Rig::new();
        let dir = rig.chat("short", 3, 16);
        let page = rig.store.read_page(rig.cwd(), "short", None).unwrap();
        assert_eq!(page.records, rig.store.read(rig.cwd(), "short").unwrap());
        assert!(!page.has_more);
        assert!(page.earlier.is_empty());
        assert!(!dir.join(PAGES_FILE).exists());
        std::fs::write(dir.join("journal.jsonl"), "{\"seq\":1}\n").unwrap();
        assert!(rig.store.read_page(rig.cwd(), "short", None).is_err());
    }

    #[test]
    fn a_page_tolerates_what_a_complete_read_tolerates() {
        let rig = Rig::new();
        let dir = rig.chat("torn", 200, 16 * 1024);
        let file = dir.join("journal.jsonl");
        let whole = std::fs::read(&file).unwrap();
        // A half-written last line, and a bad line in the middle of the newest turns.
        let mut torn = whole.clone();
        torn.extend_from_slice(b"{\"schemaVersion\":1,\"seq\":999,\"ev");
        let at = whole.len() - 1024;
        let at = at + whole[at..].iter().position(|b| *b == b'\n').unwrap() + 1;
        torn.splice(at..at, b"{bad\n".iter().copied());
        std::fs::write(&file, &torn).unwrap();
        let page = rig.store.read_page(rig.cwd(), "torn", None).unwrap();
        assert!(page.has_more);
        assert_eq!(page.records.last().unwrap()["event"]["type"], "turn_ended");
        assert!(page.records.iter().all(|r| r["seq"] != 999));
        // Reading changed nothing.
        assert_eq!(std::fs::read(&file).unwrap(), torn);
    }

    #[test]
    fn the_map_follows_appends_and_is_rebuilt_when_the_journal_no_longer_matches() {
        let rig = Rig::new();
        let dir = rig.chat("mapped", 200, 16 * 1024);
        let map = dir.join(PAGES_FILE);
        rig.store.read_page(rig.cwd(), "mapped", None).unwrap();
        let built = std::fs::read(&map).unwrap();

        // Nothing new: no write. A sentinel in the file shows it was used and not rebuilt.
        let mut sentinel: Value = serde_json::from_slice(&built).unwrap();
        sentinel["plan"] = json!([0, 1]);
        std::fs::write(&map, sentinel.to_string()).unwrap();
        rig.store.read_page(rig.cwd(), "mapped", None).unwrap();
        let unchanged: Value = serde_json::from_slice(&std::fs::read(&map).unwrap()).unwrap();
        assert_eq!(unchanged["plan"], json!([0, 1]));

        // An append is read from where the map stopped.
        let mut journal = rig.store.open(rig.cwd(), "mapped").unwrap();
        journal
            .append(
                "new",
                json!({"type":"turn_started","messageId":"n","content":"go"}),
                None,
            )
            .unwrap();
        drop(journal);
        let page = rig.store.read_page(rig.cwd(), "mapped", None).unwrap();
        assert_eq!(page.records.last().unwrap()["event"]["messageId"], "n");
        let extended: Value = serde_json::from_slice(&std::fs::read(&map).unwrap()).unwrap();
        assert_eq!(extended["plan"], json!([0, 1]));
        assert_eq!(extended["turns"].as_array().unwrap().len(), 201);

        // A journal replaced with other bytes does not match, and a broken map is rebuilt.
        let file = dir.join("journal.jsonl");
        let mut bytes = std::fs::read(&file).unwrap();
        let cut = bytes.len() / 2;
        let cut = cut + bytes[cut..].iter().position(|b| *b == b'\n').unwrap() + 1;
        bytes.truncate(cut);
        std::fs::write(&file, &bytes).unwrap();
        let shorter = pages_back(&rig, "mapped");
        let joined: Vec<Value> = shorter
            .iter()
            .rev()
            .flat_map(|page| page.records.clone())
            .collect();
        assert_eq!(
            joined.len(),
            std::str::from_utf8(&bytes).unwrap().lines().count()
        );
        std::fs::write(&map, b"{broken").unwrap();
        assert!(
            rig.store
                .read_page(rig.cwd(), "mapped", None)
                .unwrap()
                .has_more
        );
        let rebuilt: Value = serde_json::from_slice(&std::fs::read(&map).unwrap()).unwrap();
        assert!(rebuilt["plan"].is_null());
    }

    #[test]
    fn what_the_chat_shows_now_comes_with_the_first_page_when_it_is_older() {
        let rig = Rig::new();
        let cwd = rig.cwd().to_owned();
        let mut journal = rig.store.open(&cwd, "state").unwrap();
        let turn = |journal: &mut super::super::Journal, name: &str, events: Vec<Value>| {
            journal
                .append(
                    name,
                    json!({"type":"turn_started","messageId":name,"content":"go"}),
                    None,
                )
                .unwrap();
            for event in events {
                journal.append(name, event, None).unwrap();
            }
            journal
                .append(
                    name,
                    json!({"type":"turn_ended","status":"completed"}),
                    None,
                )
                .unwrap();
        };
        let group = |run: &str, tasks: Value| json!({"rootRunId":run,"tasks":tasks});
        turn(
            &mut journal,
            "r1",
            vec![
                json!({"type":"goal_set","goalId":"old","objective":"first","status":"active","turnsUsed":0}),
                json!({"type":"plan_updated","steps":[{"step":"old","status":"done"}]}),
                json!({"type":"mcp_uncertain","toolCallId":"m","message":"inspect"}),
            ],
        );
        turn(
            &mut journal,
            "r2",
            vec![
                json!({"type":"goal_set","goalId":"g","objective":"ship","status":"active","turnsUsed":0}),
                json!({"type":"goal_updated","goalId":"g","status":"active","turnsUsed":1}),
                json!({"type":"goal_updated","goalId":"g","status":"active","turnsUsed":2}),
                json!({"type":"plan_updated","steps":[{"step":"new","status":"pending"}]}),
                json!({"type":"delegation_started","group":group("r2",json!([]))}),
                json!({"type":"delegation_task_updated","task":{"taskId":"t1"}}),
                json!({"type":"delegation_group_updated","group":group("r2",json!([{"taskId":"t1"}]))}),
                json!({"type":"delegation_group_updated","group":group("r2",json!([{"taskId":"t1"},{"taskId":"t2"}]))}),
                json!({"type":"delegation_effect_uncertain","toolCallId":"e","message":"inspect"}),
            ],
        );
        // Far more than a page of turns.
        let text = "z".repeat(64 * 1024);
        for index in 0..40 {
            let run = format!("later-{index}");
            turn(
                &mut journal,
                &run,
                vec![json!({"type":"text_delta","messageId":"a","text":text})],
            );
        }

        let page = rig.store.read_page(&cwd, "state", None).unwrap();
        assert!(page.has_more);
        let kinds: Vec<&str> = page
            .earlier
            .iter()
            .map(|r| r["event"]["type"].as_str().unwrap())
            .collect();
        assert_eq!(
            kinds,
            [
                "mcp_uncertain",
                "goal_set",
                "goal_updated",
                "plan_updated",
                "delegation_started",
                "delegation_group_updated",
                "delegation_effect_uncertain",
            ]
        );
        assert_eq!(page.earlier[1]["event"]["goalId"], "g");
        assert_eq!(page.earlier[2]["event"]["turnsUsed"], 2);
        assert_eq!(
            page.earlier[5]["event"]["group"]["tasks"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        // Exactly the records as the file has them, in journal order. (These task records are only the
        // fields the map looks at, so the file is read directly: `Store::read` would validate them.)
        let (all, _) = parse_lines(&std::fs::read(journal.dir.join("journal.jsonl")).unwrap());
        for record in &page.earlier {
            assert!(all.contains(record));
            assert!(!page.records.contains(record));
        }
        let seqs: Vec<u64> = page
            .earlier
            .iter()
            .map(|r| r["seq"].as_u64().unwrap())
            .collect();
        assert!(seqs.windows(2).all(|pair| pair[0] < pair[1]));
        // An older page brings none: its rows are already on screen.
        let older = rig
            .store
            .read_page(&cwd, "state", page.records[0]["seq"].as_u64())
            .unwrap();
        assert!(older.earlier.is_empty());

        // The readers of the task records need no other line.
        let tasks = rig.store.read_delegation(&cwd, "state").unwrap();
        assert_eq!(tasks.len(), 5);
        assert!(tasks.iter().all(|r| r["event"]["type"]
            .as_str()
            .unwrap()
            .starts_with("delegation_")));
        let run = rig.store.read_task_run(&cwd, "state", "r2").unwrap();
        assert_eq!(run.first().unwrap()["event"]["type"], "turn_started");
        assert!(run.iter().all(|r| r["runId"] == "r2"));
        assert_eq!(run.len(), 11);
        assert!(rig
            .store
            .read_task_run(&cwd, "state", "absent")
            .unwrap()
            .is_empty());
        let starts = rig.store.read_turn_starts(&cwd, "state").unwrap();
        assert_eq!(starts.len(), 42);
        assert!(starts.iter().all(|r| r["event"]["type"] == "turn_started"));

        // A goal update inside the page folds on the `goal_set` before it, and is not sent twice.
        journal
            .append(
                "later-39",
                json!({"type":"goal_updated","goalId":"g","status":"waiting","turnsUsed":3}),
                None,
            )
            .unwrap();
        drop(journal);
        let page = rig.store.read_page(&cwd, "state", None).unwrap();
        let goal: Vec<&str> = page
            .earlier
            .iter()
            .filter_map(|r| r["event"]["type"].as_str())
            .filter(|kind| kind.starts_with("goal_"))
            .collect();
        assert_eq!(goal, ["goal_set"]);
        assert_eq!(page.records.last().unwrap()["event"]["turnsUsed"], 3);
    }

    #[test]
    fn pages_keep_a_withdrawal_with_its_turn() {
        // `turn_withdrawn` is written after the turn's end and before the next send, and a page is
        // cut only at a send, so a page that holds the withdrawn turn holds its withdrawal.
        let rig = Rig::new();
        let mut journal = rig.store.open(rig.cwd(), "withdrawn").unwrap();
        let text = "x".repeat(16 * 1024);
        for turn in 0..150 {
            let run = format!("run-{turn}");
            journal
                .append(
                    &run,
                    json!({"type":"turn_started","messageId":format!("u{turn}"),"content":"go"}),
                    None,
                )
                .unwrap();
            journal
                .append(
                    &run,
                    json!({"type":"text_delta","messageId":"a","text":text}),
                    None,
                )
                .unwrap();
            journal
                .append(
                    &run,
                    json!({"type":"turn_ended","status":"completed"}),
                    None,
                )
                .unwrap();
            if turn % 3 == 0 {
                journal
                    .append(
                        &format!("withdrawal-{turn}"),
                        json!({"type":"turn_withdrawn","messageId":format!("u{turn}"),"withdrawnRunId":run,"reason":"edit"}),
                        None,
                    )
                    .unwrap();
            }
        }
        drop(journal);
        let pages = pages_back(&rig, "withdrawn");
        assert!(pages.len() > 2);
        let mut seen = 0;
        for page in &pages {
            for record in page
                .records
                .iter()
                .filter(|r| r["event"]["type"] == "turn_withdrawn")
            {
                seen += 1;
                assert!(
                    page.records
                        .iter()
                        .any(|r| r["event"]["type"] == "turn_started"
                            && r["runId"] == record["event"]["withdrawnRunId"]),
                    "a withdrawal without its turn on the page"
                );
            }
        }
        assert_eq!(seen, 50);
    }

    /// The seqs of the records a turn holds, from a complete read.
    fn seqs_of(records: &[Value], run: &str) -> Vec<u64> {
        records
            .iter()
            .filter(|r| r["runId"] == run)
            .map(|r| r["seq"].as_u64().unwrap())
            .collect()
    }

    #[test]
    fn a_turn_range_is_exactly_one_turn_on_a_mapped_journal() {
        let rig = Rig::new();
        rig.chat("long", 200, 16 * 1024);
        let all = rig.store.read(rig.cwd(), "long").unwrap();
        let wanted = seqs_of(&all, "run-57");
        assert_eq!(wanted.len(), 3);
        let (file, start, end) = rig
            .store
            .turn_range(rig.cwd(), "long", wanted[0])
            .unwrap()
            .unwrap();
        assert!(start > 0 && end > start);
        let records = read_records(&file, start, end, "long").unwrap();
        assert_eq!(records.len(), 3);
        assert!(records.iter().all(|r| r["runId"] == "run-57"));
        // The last turn runs to the end of the journal, and a seq that starts no turn has no range.
        let last = seqs_of(&all, "run-199");
        let (file, start, end) = rig
            .store
            .turn_range(rig.cwd(), "long", last[0])
            .unwrap()
            .unwrap();
        assert_eq!(end, file.metadata().unwrap().len());
        assert!(start < end);
        assert!(rig
            .store
            .turn_range(rig.cwd(), "long", wanted[1])
            .unwrap()
            .is_none());
    }

    #[test]
    fn turn_records_equal_a_complete_read_on_both_kinds_of_journal() {
        let rig = Rig::new();
        for (id, turns, bytes) in [("long", 200, 16 * 1024), ("short", 4, 16)] {
            rig.chat(id, turns, bytes);
            let all = rig.store.read(rig.cwd(), id).unwrap();
            let wanted = seqs_of(&all, "run-3");
            let got = rig
                .store
                .read_turn_records(rig.cwd(), id, wanted[0], &[wanted[2], wanted[1]])
                .unwrap();
            let expected: Vec<Value> = all
                .iter()
                .filter(|r| r["seq"] == wanted[1] || r["seq"] == wanted[2])
                .cloned()
                .collect();
            assert_eq!(got, expected, "{id}");
            // A record of a later turn is not this turn's, mapped journal or not.
            let later = seqs_of(&all, "run-4");
            if let Some(later) = later.get(1) {
                assert!(
                    rig.store
                        .read_turn_records(rig.cwd(), id, wanted[0], &[*later])
                        .unwrap()
                        .is_empty(),
                    "{id}"
                );
            }
            // A record of another turn is not this turn's, and an unknown turn is an error.
            let other = seqs_of(&all, "run-0")[1];
            assert!(rig
                .store
                .read_turn_records(rig.cwd(), id, wanted[0], &[other])
                .unwrap()
                .is_empty());
            assert_eq!(
                rig.store
                    .read_turn_records(rig.cwd(), id, wanted[1], &[wanted[2]])
                    .unwrap_err(),
                "This turn was not found."
            );
        }
    }

    #[test]
    fn the_newest_turn_starts_are_read_alone_and_the_rest_counted() {
        let rig = Rig::new();
        for (id, turns, bytes) in [("long", 200, 16 * 1024), ("short", 4, 16)] {
            rig.chat(id, turns, bytes);
            let all = rig.store.read(rig.cwd(), id).unwrap();
            let starts: Vec<&Value> = all
                .iter()
                .filter(|r| r["event"]["type"] == "turn_started")
                .collect();
            let (got, omitted) = rig.store.read_newest_turn_starts(rig.cwd(), id, 3).unwrap();
            assert_eq!(omitted, starts.len() - 3, "{id}");
            let expected: Vec<Value> = starts[starts.len() - 3..]
                .iter()
                .map(|r| (*r).clone())
                .collect();
            assert_eq!(got, expected, "{id}");
            let (everything, none) = rig
                .store
                .read_newest_turn_starts(rig.cwd(), id, 1000)
                .unwrap();
            assert_eq!((everything.len(), none), (starts.len(), 0), "{id}");
        }
    }

    #[test]
    fn a_small_journal_has_a_whole_range_and_no_map() {
        let rig = Rig::new();
        let dir = rig.chat("short", 3, 16);
        let (file, start, end) = rig
            .store
            .turn_range(rig.cwd(), "short", 1)
            .unwrap()
            .unwrap();
        assert_eq!((start, end), (0, file.metadata().unwrap().len()));
        assert!(!dir.join(PAGES_FILE).exists());
    }
}
