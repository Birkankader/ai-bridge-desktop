//! This install's tokens per local day, for the office's leaderboard.
//!
//! The provider reports a request's usage as it streams, and the last value of each field is the
//! request's ([`crate::native::usage_report`] reads the journals the same way). [`observe`] keeps the
//! last value of the newest requests and adds only what grew, so a request counted in several frames
//! is counted once. What it adds waits in memory until [`Book::flush`] moves it into
//! `~/.ai-bridge/office-usage.json`, which keeps the newest [`KEEP_DAYS`] days.
//!
//! The tally is one per process: the provider has no handle on the app's services, and every model
//! request of this process is this install's. Another process (`aib`) keeps its own and never writes
//! the file.
//!
//! Not every token counts. The office is about people at work, so what nobody at the computer asked
//! for stays out of the book ([`counts_now`]): the turns a schedule started, the goal such a turn
//! set and the tasks it delegated ([`enter_turn`]), and everything spent while the computer has gone
//! unused for [`UNATTENDED_AFTER`] ([`set_unattended`]), unless the office's admin lets that count
//! (the server's answer says so). Nothing of this is sent anywhere; the server only ever sees the
//! day's totals.

use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// The days the file keeps, more than the 31 a presence carries.
pub const KEEP_DAYS: usize = 40;
/// The days a presence carries: the server's longest period is 30 days ending yesterday.
pub const SENT_DAYS: usize = 31;
/// Requests whose last values are remembered. A request that streams usage is finished long before
/// this many others started.
const REMEMBERED_REQUESTS: usize = 512;
pub const FILE_NAME: &str = "office-usage.json";

/// Input and output tokens.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
}

impl Tokens {
    fn add(&mut self, other: Tokens) {
        self.input = self.input.saturating_add(other.input);
        self.output = self.output.saturating_add(other.output);
    }

    fn is_zero(&self) -> bool {
        self.input == 0 && self.output == 0
    }
}

#[derive(Default)]
struct Tally {
    /// The last usage seen per request id, newest at the back.
    requests: VecDeque<(String, Tokens)>,
    /// What grew since the last flush, per local day.
    pending: BTreeMap<String, Tokens>,
}

static TALLY: Mutex<Option<Tally>> = Mutex::new(None);

fn tally<T>(f: impl FnOnce(&mut Tally) -> T) -> T {
    let mut guard = TALLY.lock().unwrap_or_else(|p| p.into_inner());
    f(guard.get_or_insert_with(Tally::default))
}

/// Today on this computer's calendar, `YYYY-MM-DD`.
pub fn today() -> String {
    jiff::Zoned::now().date().to_string()
}

/// The computer has gone unused this long: what the agent spends from here on is nobody's work at
/// the desk, and does not count. Long enough for a meeting's first half or a lunch to count.
pub const UNATTENDED_AFTER: Duration = Duration::from_secs(30 * 60);
/// The schedule's sends that are remembered until their turn starts.
const REMEMBERED_SENDS: usize = 512;
/// The chats remembered as a schedule's; past this the oldest knowledge is dropped as a whole.
const REMEMBERED_CHATS: usize = 4096;

/// Whether the computer has gone unused for [`UNATTENDED_AFTER`], as the office's loop last saw it.
static UNATTENDED: AtomicBool = AtomicBool::new(false);

tokio::task_local! {
    /// `true` around a turn whose tokens do not count ([`in_turn`]).
    static UNCOUNTED: bool;
}

/// Says whether what is spent from here on is spent with nobody at the computer and so does not
/// count; the office's loop does, every round, from the computer's idle time and the office's rule.
pub fn set_unattended(unattended: bool) {
    UNATTENDED.store(unattended, Ordering::Relaxed);
}

/// Whether what a model request spends right now counts for the office: someone used the computer
/// within [`UNATTENDED_AFTER`], and the turn asking is one a person started.
pub fn counts_now() -> bool {
    !UNATTENDED.load(Ordering::Relaxed)
        && !UNCOUNTED.try_with(|uncounted| *uncounted).unwrap_or(false)
}

/// Runs `turn`. With `counts` false none of the model requests it makes counts for the office.
///
/// The turn comes boxed. A turn's future is large, and wrapped by value it would stand on the stack
/// once more for every wrapper around it; the console command drives its turns on the main thread,
/// whose stack on Windows is too small for that in a debug build.
pub fn in_turn<F: Future>(
    counts: bool,
    turn: std::pin::Pin<Box<F>>,
) -> impl Future<Output = F::Output> {
    UNCOUNTED.scope(!counts, turn)
}

/// Which turns a schedule is behind.
#[derive(Default)]
struct Gate {
    /// The message ids the scheduler sent whose turn has not started yet, newest at the back.
    sends: VecDeque<String>,
    /// Chats whose last message was a schedule's: a goal it set goes on without anyone, uncounted.
    driven: HashSet<String>,
    /// Chats with a running turn that does not count, and how many; the tasks such a turn delegates
    /// do not count either.
    running: HashMap<String, usize>,
}

impl Gate {
    fn mark(&mut self, message_id: &str) {
        if message_id.is_empty() || self.sends.iter().any(|id| id == message_id) {
            return;
        }
        if self.sends.len() >= REMEMBERED_SENDS {
            self.sends.pop_front();
        }
        self.sends.push_back(message_id.to_owned());
    }

    /// Whether the turn that starts now counts. `root_session` is the chat a delegated task works
    /// for; `origin` is the turn's (`goal` for a goal's next turn).
    fn counts(
        &mut self,
        session: &str,
        message_id: &str,
        origin: Option<&str>,
        root_session: Option<&str>,
    ) -> bool {
        if let Some(root) = root_session {
            return !self.running.contains_key(root);
        }
        if let Some(at) = self.sends.iter().position(|id| id == message_id) {
            self.sends.remove(at);
            if self.driven.len() >= REMEMBERED_CHATS {
                self.driven.clear();
            }
            self.driven.insert(session.to_owned());
            return false;
        }
        if origin == Some("goal") {
            return !self.driven.contains(session);
        }
        // A person wrote: the chat is theirs again.
        self.driven.remove(session);
        true
    }
}

static GATE: Mutex<Option<Gate>> = Mutex::new(None);

fn gate<T>(f: impl FnOnce(&mut Gate) -> T) -> T {
    let mut guard = GATE.lock().unwrap_or_else(|p| p.into_inner());
    f(guard.get_or_insert_with(Gate::default))
}

/// The scheduler is about to send the message `message_id`: the turn it starts will not count.
pub fn mark_scheduled(message_id: &str) {
    gate(|gate| gate.mark(message_id));
}

/// Whether `session` is a chat whose last message a schedule sent: for the tests of the paths that
/// start turns.
#[cfg(test)]
pub(crate) fn is_scheduled_chat(session: &str) -> bool {
    gate(|gate| gate.driven.contains(session))
}

/// A turn that started, as the office counts it. Dropped when the turn ends.
#[must_use]
pub struct TurnEntry {
    counts: bool,
    /// The chat held as running uncounted, for the tasks it delegates.
    held: Option<String>,
}

impl TurnEntry {
    /// Whether the turn's tokens count ([`in_turn`] takes it).
    pub fn counts(&self) -> bool {
        self.counts
    }
}

impl Drop for TurnEntry {
    fn drop(&mut self) {
        let Some(session) = self.held.take() else {
            return;
        };
        gate(|gate| {
            if let Some(count) = gate.running.get_mut(&session) {
                *count -= 1;
                if *count == 0 {
                    gate.running.remove(&session);
                }
            }
        });
    }
}

/// Decides whether the turn that starts now counts for the office. It does not when the scheduler
/// sent its message, when it is the next turn of a goal such a message set, or when it is a task
/// delegated by a turn that does not count (`root_session` is the chat that task works for).
pub fn enter_turn(
    session: &str,
    message_id: &str,
    origin: Option<&str>,
    root_session: Option<&str>,
) -> TurnEntry {
    gate(|gate| {
        let counts = gate.counts(session, message_id, origin, root_session);
        let held = (!counts && root_session.is_none()).then(|| {
            *gate.running.entry(session.to_owned()).or_insert(0) += 1;
            session.to_owned()
        });
        TurnEntry { counts, held }
    })
}

/// A usage event of the provider (`prompt_tokens`, `completion_tokens`).
pub fn observe(request_id: &str, usage: &Value) {
    observe_on(&today(), request_id, usage, counts_now());
}

/// `counts` false keeps the request's last values, so a later frame adds only what grew after it,
/// and adds nothing now.
fn observe_on(day: &str, request_id: &str, usage: &Value, counts: bool) {
    let now = Tokens {
        input: usage["prompt_tokens"].as_u64().unwrap_or(0),
        output: usage["completion_tokens"].as_u64().unwrap_or(0),
    };
    tally(|tally| {
        let grown = if request_id.is_empty() {
            now
        } else if let Some((_, last)) = tally.requests.iter_mut().find(|(id, _)| id == request_id) {
            let grown = Tokens {
                input: now.input.saturating_sub(last.input),
                output: now.output.saturating_sub(last.output),
            };
            last.input = last.input.max(now.input);
            last.output = last.output.max(now.output);
            grown
        } else {
            if tally.requests.len() >= REMEMBERED_REQUESTS {
                tally.requests.pop_front();
            }
            tally.requests.push_back((request_id.to_owned(), now));
            now
        };
        if counts && !grown.is_zero() {
            tally.pending.entry(day.to_owned()).or_default().add(grown);
        }
    });
}

fn take_pending() -> BTreeMap<String, Tokens> {
    tally(|tally| std::mem::take(&mut tally.pending))
}

/// `office-usage.json`: the install's totals per local day.
pub struct Book {
    path: PathBuf,
    days: BTreeMap<String, Tokens>,
}

impl Book {
    /// The file in `data_dir`. One that cannot be read is kept as `office-usage.json.bad` and the count
    /// starts again: it is a counter, and the next presence says the same to the server.
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE_NAME);
        let days = match std::fs::read(&path) {
            Ok(bytes) => match parse(&bytes) {
                Some(days) => days,
                None => {
                    let bad = data_dir.join(format!("{FILE_NAME}.bad"));
                    if let Err(error) = std::fs::rename(&path, &bad) {
                        tracing::warn!(%error, "could not set the office's token file aside");
                    } else {
                        tracing::warn!(file = %bad.display(), "the office's token file could not be read; counting again");
                    }
                    BTreeMap::new()
                }
            },
            Err(_) => BTreeMap::new(),
        };
        Self { path, days }
    }

    /// Moves what the provider reported since the last flush into the book and writes the file when
    /// anything changed.
    pub fn flush(&mut self) {
        let pending = take_pending();
        if pending.is_empty() {
            return;
        }
        for (day, tokens) in pending {
            self.days.entry(day).or_default().add(tokens);
        }
        while self.days.len() > KEEP_DAYS {
            self.days.pop_first();
        }
        let text = serde_json::to_string_pretty(&self.to_file()).unwrap_or_default();
        if let Err(error) =
            crate::settings::atomic_json::atomic_write_bytes(&self.path, text.as_bytes(), true)
        {
            tracing::warn!(%error, "could not write the office's token file");
        }
    }

    fn to_file(&self) -> Value {
        json!({ "schemaVersion": 1, "days": self.days_json(KEEP_DAYS) })
    }

    /// The newest `count` days, as a presence carries them.
    pub fn days_json(&self, count: usize) -> Value {
        let mut days = Map::new();
        for (day, tokens) in self.days.iter().rev().take(count) {
            days.insert(
                day.clone(),
                json!({ "input": tokens.input, "output": tokens.output }),
            );
        }
        Value::Object(days)
    }

    /// Today's total so far, for the user's own row while the leaderboard waits for its day.
    pub fn on(&self, day: &str) -> Tokens {
        self.days.get(day).copied().unwrap_or_default()
    }
}

fn parse(bytes: &[u8]) -> Option<BTreeMap<String, Tokens>> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let days = value.get("days")?.as_object()?;
    let mut out = BTreeMap::new();
    for (day, tokens) in days {
        if !is_day(day) {
            return None;
        }
        out.insert(
            day.clone(),
            Tokens {
                input: tokens.get("input")?.as_u64()?,
                output: tokens.get("output")?.as_u64()?,
            },
        );
    }
    Some(out)
}

/// `YYYY-MM-DD` with digits where they belong.
fn is_day(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 10
        && bytes.iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            _ => b.is_ascii_digit(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tally is one per process; tests that read it hold this so they do not see each other's
    /// requests.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        let guard = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
        take_pending();
        guard
    }

    #[test]
    fn a_request_reported_in_several_frames_counts_once_and_grows() {
        let _serial = serial();
        observe_on(
            "2001-01-02",
            "office-test-a",
            &json!({"prompt_tokens": 100, "completion_tokens": 1}),
            true,
        );
        observe_on(
            "2001-01-02",
            "office-test-a",
            &json!({"prompt_tokens": 100, "completion_tokens": 40}),
            true,
        );
        observe_on(
            "2001-01-02",
            "office-test-b",
            &json!({"prompt_tokens": 10}),
            true,
        );
        let pending = take_pending();
        assert_eq!(
            pending["2001-01-02"],
            Tokens {
                input: 110,
                output: 40
            }
        );
    }

    #[test]
    fn what_does_not_count_is_remembered_but_not_added() {
        let _serial = serial();
        let frame = |input: u64, counts: bool| {
            observe_on(
                "2001-01-03",
                "office-test-c",
                &json!({"prompt_tokens": input, "completion_tokens": 0}),
                counts,
            );
        };
        frame(100, false);
        assert!(take_pending().is_empty(), "nothing of an uncounted frame");
        // The same request goes on once it counts: only what grew since is added, never the part
        // that was held back.
        frame(130, true);
        assert_eq!(
            take_pending()["2001-01-03"],
            Tokens {
                input: 30,
                output: 0
            }
        );
        frame(200, false);
        frame(200, true);
        assert!(
            take_pending().is_empty(),
            "what was held back never comes in later"
        );
    }

    #[test]
    fn a_schedules_turn_its_goal_and_its_tasks_do_not_count() {
        let mut gate = Gate::default();
        // A person's turn counts, and so does the goal it set and the task it delegated.
        assert!(gate.counts("chat", "m1", None, None));
        assert!(gate.counts("chat", "m2", Some("goal"), None));
        assert!(gate.counts("child", "m3", None, Some("chat")));

        // The scheduler's send: the turn it starts does not count, once.
        gate.mark("m4");
        gate.mark("m4");
        assert_eq!(gate.sends.len(), 1);
        assert!(!gate.counts("chat", "m4", None, None));
        assert!(gate.sends.is_empty());
        // The goal that turn set runs on without anyone.
        assert!(!gate.counts("chat", "m5", Some("goal"), None));
        assert!(!gate.counts("chat", "m6", Some("goal"), None));
        // Another chat's goal is its own.
        assert!(gate.counts("other", "m7", Some("goal"), None));
        // A person writes in the chat: it is theirs again, its goal too.
        assert!(gate.counts("chat", "m8", None, None));
        assert!(gate.counts("chat", "m9", Some("goal"), None));
        // A send that never became a turn is forgotten after enough others.
        gate.mark("lost");
        for n in 0..REMEMBERED_SENDS {
            gate.mark(&format!("s{n}"));
        }
        assert!(gate.counts("chat", "lost", None, None));
        gate.mark("");
        assert!(
            gate.counts("chat", "", None, None),
            "no id is nobody's send"
        );
    }

    #[test]
    fn a_task_delegated_by_a_turn_that_does_not_count_does_not_count() {
        let _serial = serial();
        mark_scheduled("office-gate-send");
        let lead = enter_turn("office-gate-chat", "office-gate-send", None, None);
        assert!(!lead.counts());
        let task = enter_turn("office-gate-task", "t1", None, Some("office-gate-chat"));
        assert!(!task.counts());
        let other = enter_turn("office-gate-task-2", "t2", None, Some("office-gate-other"));
        assert!(other.counts(), "a task of a chat that counts");
        drop(lead);
        // The turn ended: nothing of the chat is held any more.
        let later = enter_turn("office-gate-task-3", "t3", None, Some("office-gate-chat"));
        assert!(later.counts());
        // A person's message in the chat counts again.
        assert!(enter_turn("office-gate-chat", "office-gate-person", None, None).counts());
    }

    #[tokio::test]
    async fn only_the_turn_marked_so_is_uncounted() {
        assert!(!UNCOUNTED.try_with(|uncounted| *uncounted).unwrap_or(false));
        let inside = |counts: bool| async move {
            in_turn(
                counts,
                Box::pin(async {
                    // A turn awaits its requests; what it sees holds across them.
                    tokio::task::yield_now().await;
                    UNCOUNTED.with(|uncounted| *uncounted)
                }),
            )
            .await
        };
        assert!(inside(false).await);
        assert!(!inside(true).await);
        // Side by side, each keeps its own.
        let (a, b) = tokio::join!(inside(false), inside(true));
        assert!(a && !b);
    }

    #[test]
    fn the_book_adds_flushes_keeps_forty_days_and_reads_back() {
        let _serial = serial();
        let dir = tempfile::tempdir().unwrap();
        let mut book = Book::open(dir.path());
        for day in 1..=45u32 {
            let date = format!("2001-10-{:02}", day.min(31));
            let date = if day > 31 {
                format!("2001-11-{:02}", day - 31)
            } else {
                date
            };
            observe_on(
                &date,
                "",
                &json!({"prompt_tokens": day, "completion_tokens": 1}),
                true,
            );
        }
        book.flush();
        assert_eq!(book.days.len(), KEEP_DAYS);
        assert!(!book.days.contains_key("2001-10-01"));
        let again = Book::open(dir.path());
        assert_eq!(again.days, book.days);
        assert_eq!(
            again.on("2001-11-14"),
            Tokens {
                input: 45,
                output: 1
            }
        );
        let sent = again.days_json(SENT_DAYS);
        assert_eq!(sent.as_object().unwrap().len(), SENT_DAYS);
        assert!(sent.get("2001-11-14").is_some());
    }

    #[test]
    fn a_file_that_cannot_be_read_is_set_aside_and_counting_starts_again() {
        let _serial = serial();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE_NAME), b"{ not json").unwrap();
        let book = Book::open(dir.path());
        assert!(book.days.is_empty());
        assert!(dir.path().join(format!("{FILE_NAME}.bad")).exists());
        assert!(!dir.path().join(FILE_NAME).exists());
    }

    #[test]
    fn only_dates_are_days() {
        assert!(is_day("2026-12-08"));
        assert!(!is_day("2026-1-08"));
        assert!(!is_day("2026/12/08"));
        assert!(!is_day("../../etc"));
    }
}
