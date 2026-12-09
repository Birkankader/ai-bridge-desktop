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

use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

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

/// A usage event of the provider (`prompt_tokens`, `completion_tokens`).
pub fn observe(request_id: &str, usage: &Value) {
    observe_on(&today(), request_id, usage);
}

fn observe_on(day: &str, request_id: &str, usage: &Value) {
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
        if !grown.is_zero() {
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
        );
        observe_on(
            "2001-01-02",
            "office-test-a",
            &json!({"prompt_tokens": 100, "completion_tokens": 40}),
        );
        observe_on("2001-01-02", "office-test-b", &json!({"prompt_tokens": 10}));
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
