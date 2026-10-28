//! Ports `backgroundTaskOutputWatcher.test.ts` (real files, the real `notify` watcher, generous
//! timeouts) and `backgroundTaskOutputWatcher.scheduling.test.ts` (the scheduling, with a fake
//! file watcher and a scripted reader, as the Node test mocked `fs.watch` and the reader).
//!
//! Not ported: "waits for outgoing capacity before reading another snapshot". It tested the
//! WebSocket's back-pressure (`await sendTo`); a push to a window is a fire-and-forget event here,
//! so there is no outgoing queue to wait for.

use super::*;
use crate::testing::RecordingSink;
use std::collections::VecDeque;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc;
use std::time::Instant;

async fn eventually(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn pause(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

fn pushes(sink: &RecordingSink, connection: &str) -> Vec<Value> {
    sink.sent_to(connection)
        .into_iter()
        .filter(|envelope| envelope.kind == "BACKGROUND_TASK_OUTPUT_CHANGED")
        .filter_map(|envelope| envelope.payload)
        .collect()
}

fn texts(sink: &RecordingSink, connection: &str) -> Vec<String> {
    pushes(sink, connection)
        .iter()
        .map(|payload| payload["text"].as_str().unwrap_or_default().to_owned())
        .collect()
}

// --- real files -------------------------------------------------------------------------------

struct Real {
    _dir: tempfile::TempDir,
    root: PathBuf,
    sink: Arc<RecordingSink>,
    watchers: BackgroundOutputWatchers,
    roots: BackgroundRoots,
}

/// A tmp root, the real reader and the real file watcher.
fn real() -> Real {
    let dir = tempfile::tempdir().unwrap();
    let root = real_path(dir.path()).unwrap();
    let sink = Arc::new(RecordingSink::default());
    let watchers = BackgroundOutputWatchers::new(sink.clone());
    let roots = BackgroundRoots::new(&root, root.join("config"));
    Real {
        _dir: dir,
        root,
        sink,
        watchers,
        roots,
    }
}

impl Real {
    fn file(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn watch(&self, connection: &str, file: &Path) {
        self.watchers
            .watch(connection, &file.to_string_lossy(), &self.roots);
    }

    fn unwatch(&self, connection: &str, file: &Path) {
        self.watchers.unwatch(connection, &file.to_string_lossy());
    }

    fn pushes(&self, connection: &str) -> Vec<Value> {
        pushes(&self.sink, connection)
    }
}

fn append(path: &Path, text: &str) {
    use std::io::Write;
    std::fs::OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
}

#[tokio::test]
async fn pushes_the_current_content_immediately_on_watch_then_again_after_the_file_changes() {
    let r = real();
    let file = r.file("task.output");
    std::fs::write(&file, "count: 1\n").unwrap();

    r.watch("conn-1", &file);
    eventually("the first push", || !r.pushes("conn-1").is_empty()).await;
    let first = &r.pushes("conn-1")[0];
    assert_eq!(first["outputFile"], file.to_string_lossy().as_ref());
    assert_eq!(first["kind"], "snapshot");
    assert_eq!(first["text"], "count: 1\n");
    assert_eq!(first["offset"], 0);
    assert_eq!(first["endOffset"], 9);
    assert_eq!(first["truncated"], false);
    assert_eq!(r.pushes("conn-1").len(), 1);
    // It is a push to that window, with the type and no request id.
    let envelope = &r.sink.sent_to("conn-1")[0];
    assert_eq!(envelope.kind, "BACKGROUND_TASK_OUTPUT_CHANGED");
    assert_eq!(envelope.request_id, None);

    append(&file, "count: 2\n");
    // Past the 200 ms debounce.
    eventually("the append", || r.pushes("conn-1").len() >= 2).await;
    let last = r.pushes("conn-1").pop().unwrap();
    assert_eq!(last["kind"], "append");
    assert_eq!(last["offset"], 9);
    assert_eq!(last["text"], "count: 2\n");

    r.unwatch("conn-1", &file);
}

#[tokio::test]
async fn debounces_rapid_successive_writes_into_one_push() {
    let r = real();
    let file = r.file("rapid.output");
    std::fs::write(&file, "").unwrap();

    r.watch("conn-1", &file);
    eventually("the initial push", || !r.pushes("conn-1").is_empty()).await;
    let after_initial = r.pushes("conn-1").len();

    for i in 0..5 {
        append(&file, &format!("line {i}\n"));
    }
    let wanted = "line 0\nline 1\nline 2\nline 3\nline 4\n";
    let gathered = || {
        r.pushes("conn-1")
            .iter()
            .skip(after_initial)
            .map(|p| p["text"].as_str().unwrap_or_default().to_owned())
            .collect::<String>()
    };
    eventually("all five lines", || gathered() == wanted).await;
    pause(500).await;

    // Five writes inside one debounce window are one push, not five. (A slow machine may let the
    // burst straddle the window edge, so two are tolerated; five never.)
    let count = r.pushes("conn-1").len() - after_initial;
    assert!((1..=2).contains(&count), "{count} pushes");
    assert_eq!(gathered(), wanted);

    r.unwatch("conn-1", &file);
}

#[tokio::test]
async fn does_not_push_after_unwatch() {
    let r = real();
    let file = r.file("stop.output");
    std::fs::write(&file, "a\n").unwrap();

    r.watch("conn-1", &file);
    eventually("the first push", || !r.pushes("conn-1").is_empty()).await;
    r.unwatch("conn-1", &file);
    assert_eq!(r.watchers.watched_files(), 0);

    let after_unwatch = r.pushes("conn-1").len();
    append(&file, "b\n");
    pause(600).await;

    assert_eq!(r.pushes("conn-1").len(), after_unwatch);
}

#[tokio::test]
async fn re_watching_the_same_connection_and_file_is_a_no_op() {
    let r = real();
    let file = r.file("dup.output");
    std::fs::write(&file, "").unwrap();

    r.watch("conn-1", &file);
    r.watch("conn-1", &file); // the same key again
    eventually("the initial push", || !r.pushes("conn-1").is_empty()).await;
    pause(300).await;
    let after_initial = r.pushes("conn-1").len();
    assert_eq!(after_initial, 1);

    append(&file, "x\n");
    eventually("the append", || r.pushes("conn-1").len() > after_initial).await;
    pause(500).await;

    // A duplicate watcher would have doubled every push from here on.
    assert_eq!(r.pushes("conn-1").len() - after_initial, 1);
    r.unwatch("conn-1", &file);
}

#[tokio::test]
async fn unwatch_all_for_connection_stops_every_watcher_for_that_connection_but_leaves_others() {
    let r = real();
    let (file_a, file_b) = (r.file("a.output"), r.file("b.output"));
    std::fs::write(&file_a, "").unwrap();
    std::fs::write(&file_b, "").unwrap();

    r.watch("conn-a", &file_a);
    r.watch("conn-b", &file_b);
    eventually("both first pushes", || {
        !r.pushes("conn-a").is_empty() && !r.pushes("conn-b").is_empty()
    })
    .await;
    assert_eq!(r.watchers.watched_files(), 2);

    r.watchers.unwatch_all_for_connection("conn-a");
    assert_eq!(r.watchers.watched_files(), 1);

    let (count_a, count_b) = (r.pushes("conn-a").len(), r.pushes("conn-b").len());
    append(&file_a, "x\n");
    append(&file_b, "y\n");
    eventually("conn-b's push", || r.pushes("conn-b").len() > count_b).await;
    pause(300).await;

    assert_eq!(
        r.pushes("conn-a").len(),
        count_a,
        "conn-a's watcher is gone"
    );
    r.unwatch("conn-b", &file_b);
}

#[tokio::test]
async fn does_not_fail_when_watching_a_file_that_does_not_exist_yet_and_delivers_it_once_it_does() {
    let r = real();
    let file = r.file("not-created-yet.output");

    r.watch("conn-1", &file);
    // An empty snapshot says: nothing there yet.
    eventually("the empty snapshot", || !r.pushes("conn-1").is_empty()).await;
    assert_eq!(texts(&r.sink, "conn-1"), [""]);

    std::fs::write(&file, "hello\n").unwrap();
    eventually("the content", || {
        texts(&r.sink, "conn-1").iter().any(|t| t == "hello\n")
    })
    .await;
    let pushed = r.pushes("conn-1");
    // The viewer already had a snapshot, so a file that appears afterwards starts it over.
    assert_eq!(pushed.last().unwrap()["kind"], "reset");
    r.unwatch("conn-1", &file);
}

#[tokio::test]
async fn a_file_replaced_by_rename_is_followed() {
    let r = real();
    let file = r.file("swap.output");
    std::fs::write(&file, "before\n").unwrap();
    r.watch("conn-1", &file);
    eventually("the first push", || !r.pushes("conn-1").is_empty()).await;

    let replacement = r.file("swap.output.new");
    std::fs::write(&replacement, "after the swap\n").unwrap();
    std::fs::rename(&replacement, &file).unwrap();
    eventually("the reset", || {
        texts(&r.sink, "conn-1")
            .iter()
            .any(|t| t == "after the swap\n")
    })
    .await;
    assert_eq!(r.pushes("conn-1").last().unwrap()["kind"], "reset");

    // And the watch is alive afterwards.
    append(&file, "more\n");
    eventually("an append after the swap", || {
        r.pushes("conn-1")
            .last()
            .is_some_and(|p| p["text"] == "more\n")
    })
    .await;
    r.unwatch("conn-1", &file);
}

#[tokio::test]
async fn two_windows_share_one_watcher_and_each_gets_its_own_snapshot() {
    let r = real();
    let file = r.file("shared.output");
    std::fs::write(&file, "shared\n").unwrap();
    r.watch("conn-1", &file);
    eventually("conn-1's snapshot", || !r.pushes("conn-1").is_empty()).await;

    r.watch("conn-2", &file);
    eventually("conn-2's snapshot", || !r.pushes("conn-2").is_empty()).await;
    assert_eq!(r.watchers.watched_files(), 1);
    assert_eq!(r.pushes("conn-2")[0]["kind"], "snapshot");
    assert_eq!(r.pushes("conn-2")[0]["text"], "shared\n");

    append(&file, "news\n");
    eventually("both appends", || {
        r.pushes("conn-1").len() >= 2 && r.pushes("conn-2").len() >= 2
    })
    .await;
    // One window leaving does not stop the other.
    r.unwatch("conn-1", &file);
    assert_eq!(r.watchers.watched_files(), 1);
    r.unwatch("conn-2", &file);
    assert_eq!(r.watchers.watched_files(), 0);
}

// --- scheduling, with a fake file watcher and a scripted reader ------------------------------

/// A file watcher that starts when told to and reports when told to.
#[derive(Default)]
struct FakeFs {
    starts: AtomicUsize,
    failures: AtomicUsize,
    callbacks: Mutex<Vec<ChangeCallback>>,
}

impl FakeFs {
    fn fail_next_starts(&self, count: usize) {
        self.failures.store(count, Ordering::SeqCst);
    }

    fn starts(&self) -> usize {
        self.starts.load(Ordering::SeqCst)
    }

    /// The `n`th watch that was started.
    fn callback(&self, n: usize) -> ChangeCallback {
        lock(&self.callbacks)[n].clone()
    }

    /// The newest watch reports a change.
    fn changed(&self) {
        let callback = lock(&self.callbacks).last().cloned().expect("a watch");
        callback(FsChange::Modified);
    }
}

impl FsWatcher for FakeFs {
    fn start(&self, _: &Path, changed: ChangeCallback) -> io::Result<Box<dyn Send>> {
        if self
            .failures
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            return Err(io::Error::new(io::ErrorKind::NotFound, "ENOENT"));
        }
        self.starts.fetch_add(1, Ordering::SeqCst);
        lock(&self.callbacks).push(changed);
        Ok(Box::new(()))
    }
}

/// What a source answers, read after read.
#[derive(Default)]
struct Script {
    queue: Mutex<VecDeque<Option<OutputUpdate>>>,
    fallback: Mutex<Option<OutputUpdate>>,
    reads: AtomicUsize,
    /// When set, the next read waits for this before answering (a slow read).
    gate: Mutex<Option<mpsc::Receiver<()>>>,
}

impl Script {
    fn answering(update: OutputUpdate) -> Arc<Self> {
        let script = Arc::new(Self::default());
        script.set_fallback(Some(update));
        script
    }

    fn set_fallback(&self, update: Option<OutputUpdate>) {
        *lock(&self.fallback) = update;
    }

    fn then(&self, update: Option<OutputUpdate>) {
        lock(&self.queue).push_back(update);
    }

    fn slow(&self) -> mpsc::Sender<()> {
        let (release, gate) = mpsc::channel();
        *lock(&self.gate) = Some(gate);
        release
    }

    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

struct ScriptSource(Arc<Script>);

impl OutputSource for ScriptSource {
    fn read(&mut self) -> io::Result<Option<OutputUpdate>> {
        let script = &self.0;
        script.reads.fetch_add(1, Ordering::SeqCst);
        if let Some(gate) = lock(&script.gate).take() {
            let _ = gate.recv_timeout(Duration::from_secs(10));
        }
        if let Some(next) = lock(&script.queue).pop_front() {
            return Ok(next);
        }
        Ok(lock(&script.fallback).clone())
    }

    fn more(&self) -> bool {
        false
    }
}

/// Hands out the scripts in order, one per file that gets a source.
struct Scripts {
    scripts: Mutex<VecDeque<Arc<Script>>>,
    opened: AtomicUsize,
}

impl SourceFactory for Scripts {
    fn open(&self, _: &BackgroundRoots, _: &Path) -> Box<dyn OutputSource> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        let mut scripts = lock(&self.scripts);
        let script = if scripts.len() > 1 {
            scripts.pop_front().unwrap()
        } else {
            scripts.front().cloned().expect("a script")
        };
        Box::new(ScriptSource(script))
    }
}

struct Fake {
    sink: Arc<RecordingSink>,
    fs: Arc<FakeFs>,
    scripts: Arc<Scripts>,
    watchers: BackgroundOutputWatchers,
    roots: BackgroundRoots,
}

const TIMING: Timing = Timing {
    debounce: Duration::from_millis(100),
    retry: Duration::from_millis(60),
};

fn fake(scripts: Vec<Arc<Script>>) -> Fake {
    let sink = Arc::new(RecordingSink::default());
    let fs = Arc::new(FakeFs::default());
    let scripts = Arc::new(Scripts {
        scripts: Mutex::new(scripts.into()),
        opened: AtomicUsize::new(0),
    });
    let watchers = BackgroundOutputWatchers::with_parts(
        sink.clone(),
        Handle::current(),
        TIMING,
        scripts.clone(),
        fs.clone(),
    );
    Fake {
        sink,
        fs,
        scripts,
        watchers,
        roots: BackgroundRoots::new("/tmp", "/claude"),
    }
}

impl Fake {
    fn watch(&self, connection: &str) {
        self.watchers.watch(connection, "/task.output", &self.roots);
    }

    fn unwatch(&self, connection: &str) {
        self.watchers.unwatch(connection, "/task.output");
    }

    fn texts(&self, connection: &str) -> Vec<String> {
        texts(&self.sink, connection)
    }
}

fn update(text: &str) -> OutputUpdate {
    OutputUpdate {
        kind: UpdateKind::Snapshot,
        offset: 0,
        end_offset: text.len() as u64,
        text: text.to_owned(),
        truncated: false,
    }
}

#[tokio::test]
async fn keeps_a_continuous_log_live_while_limiting_updates_to_the_debounce_rate() {
    let script = Script::answering(update("current"));
    let f = fake(vec![script]);
    f.watch("conn");
    eventually("the first push", || !f.texts("conn").is_empty()).await;
    pause(50).await;
    let before = f.texts("conn").len();

    // A change every few milliseconds, against a 100 ms debounce that does not move: the pushes
    // keep coming at the debounce rate, however many changes there are and however long it lasts.
    let started = Instant::now();
    for _ in 0..50 {
        f.fs.changed();
        pause(10).await;
    }
    let windows = (started.elapsed().as_millis() / TIMING.debounce.as_millis()) as usize;
    pause(150).await;

    let pushed = f.texts("conn").len() - before;
    assert!(
        pushed + 2 >= windows && pushed <= windows + 2,
        "{pushed} pushes for 50 changes over {windows} debounce windows"
    );
    assert!(pushed < 20, "{pushed} pushes for 50 changes");
}

#[tokio::test]
async fn coalesces_changes_into_one_follow_up_while_a_slow_read_is_in_flight() {
    let script = Script::answering(update("current"));
    script.then(Some(update("earlier")));
    let release = script.slow();
    let f = fake(vec![script.clone()]);
    f.watch("conn");

    for _ in 0..20 {
        f.fs.changed();
        pause(15).await;
    }
    // Let the last debounce window of those changes run out while the read is still out.
    pause(250).await;
    assert_eq!(
        script.reads(),
        1,
        "changes during a read start no second one"
    );

    release.send(()).unwrap();
    eventually("the follow-up read", || f.texts("conn").len() == 2).await;
    assert_eq!(f.texts("conn"), ["earlier", "current"]);
    pause(300).await;
    assert_eq!(script.reads(), 2, "the twenty changes cost one more read");
}

#[tokio::test]
async fn does_not_emit_a_read_that_finishes_after_unwatch_and_resubscribe() {
    let stale = Script::answering(update("stale"));
    let release = stale.slow();
    let current = Script::answering(update("current"));
    let f = fake(vec![stale.clone(), current]);

    f.watch("conn");
    eventually("the slow read to start", || stale.reads() == 1).await;
    f.fs.callback(0)(FsChange::Modified); // the old watcher is still reporting
    f.unwatch("conn");
    assert_eq!(f.watchers.watched_files(), 0);
    f.watch("conn");
    eventually("the new subscription's snapshot", || {
        f.texts("conn") == ["current"]
    })
    .await;

    release.send(()).unwrap();
    // A late error of the old watcher cannot tear down the new subscription.
    f.fs.callback(0)(FsChange::Failed);
    pause(300).await;
    assert_eq!(
        f.texts("conn"),
        ["current"],
        "the stale read is never emitted"
    );
    assert_eq!(f.fs.starts(), 2);

    f.fs.changed();
    eventually("the new subscription to go on working", || {
        f.texts("conn") == ["current", "current"]
    })
    .await;
}

#[tokio::test]
async fn loads_a_short_task_that_completed_before_its_output_file_was_created() {
    let script = Script::answering(update("current"));
    script.then(Some(update("")));
    let f = fake(vec![script]);
    f.fs.fail_next_starts(1);

    f.watch("conn");
    eventually("the retry to load the output", || {
        f.texts("conn") == ["", "current"]
    })
    .await;
    assert_eq!(
        f.fs.starts(),
        1,
        "the failed start is retried, once, and holds"
    );
    pause(250).await;
    assert_eq!(f.fs.starts(), 1);
}

#[tokio::test]
async fn keeps_retrying_a_watch_that_cannot_start() {
    let f = fake(vec![Script::answering(update("x"))]);
    f.fs.fail_next_starts(3);
    f.watch("conn");
    eventually("the fourth try to start", || f.fs.starts() == 1).await;
    f.unwatch("conn");
}

#[tokio::test]
async fn a_stopped_watcher_is_started_again() {
    let f = fake(vec![Script::answering(update("x"))]);
    f.watch("conn");
    eventually("the watch", || f.fs.starts() == 1).await;
    f.fs.callback(0)(FsChange::Failed);
    eventually("the watch to start again", || f.fs.starts() == 2).await;
    f.fs.callback(1)(FsChange::Renamed);
    eventually("a third start after a rename", || f.fs.starts() == 3).await;
}

/// A source whose first read fails, as a rename racing the open would.
struct FailsOnce(AtomicUsize);

impl OutputSource for FailsOnce {
    fn read(&mut self) -> io::Result<Option<OutputUpdate>> {
        if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
            return Err(io::Error::other("a rename raced the read"));
        }
        Ok(Some(update("recovered")))
    }

    fn more(&self) -> bool {
        false
    }
}

struct FailsOnceFactory;

impl SourceFactory for FailsOnceFactory {
    fn open(&self, _: &BackgroundRoots, _: &Path) -> Box<dyn OutputSource> {
        Box::new(FailsOnce(AtomicUsize::new(0)))
    }
}

#[tokio::test]
async fn a_failed_read_is_retried() {
    let sink = Arc::new(RecordingSink::default());
    let watchers = BackgroundOutputWatchers::with_parts(
        sink.clone(),
        Handle::current(),
        TIMING,
        Arc::new(FailsOnceFactory),
        Arc::new(FakeFs::default()),
    );
    watchers.watch(
        "conn",
        "/task.output",
        &BackgroundRoots::new("/tmp", "/claude"),
    );
    eventually("the recovered read", || {
        texts(&sink, "conn") == ["recovered"]
    })
    .await;
}

#[tokio::test]
async fn shares_one_file_watcher_and_reader_between_viewers_with_a_snapshot_for_a_late_viewer() {
    let script = Script::answering(update("current"));
    let f = fake(vec![script.clone()]);
    f.watch("conn");
    eventually("the first viewer's snapshot", || {
        f.texts("conn") == ["current"]
    })
    .await;

    // Nothing new in the file: the late viewer is served from what the entry kept.
    script.set_fallback(None);
    f.watch("other");
    eventually("the late viewer's snapshot", || {
        !f.texts("other").is_empty()
    })
    .await;
    assert_eq!(f.fs.starts(), 1);
    assert_eq!(f.scripts.opened.load(Ordering::SeqCst), 1);
    let late = pushes(&f.sink, "other").pop().unwrap();
    assert_eq!(late["kind"], "snapshot");
    assert_eq!(late["text"], "current");
    assert_eq!(late["endOffset"], 7);
    // The first viewer was not told again.
    assert_eq!(f.texts("conn"), ["current"]);

    f.watchers.unwatch_all_for_connection("conn");
    assert_eq!(f.watchers.watched_files(), 1);
    script.set_fallback(Some(OutputUpdate {
        kind: UpdateKind::Append,
        offset: 7,
        end_offset: 8,
        text: "!".into(),
        truncated: false,
    }));
    f.fs.changed();
    eventually("the append to reach the remaining viewer", || {
        f.texts("other").len() == 2
    })
    .await;
    let append = pushes(&f.sink, "other").pop().unwrap();
    assert_eq!(append["kind"], "append");
    assert_eq!(append["text"], "!");
    assert_eq!(append["offset"], 7);
    assert_eq!(f.fs.starts(), 1, "still one file watcher");
    assert_eq!(
        f.texts("conn"),
        ["current"],
        "the viewer that left hears nothing"
    );
}

#[tokio::test]
async fn a_late_viewer_gets_the_accumulated_text_and_the_truncated_flag() {
    let script = Script::answering(OutputUpdate {
        kind: UpdateKind::Snapshot,
        offset: 300_000,
        end_offset: 900_000,
        text: "head".into(),
        truncated: true,
    });
    let f = fake(vec![script.clone()]);
    f.watch("conn");
    eventually("the snapshot", || !f.texts("conn").is_empty()).await;
    script.set_fallback(Some(OutputUpdate {
        kind: UpdateKind::Append,
        offset: 900_000,
        end_offset: 900_004,
        text: "tail".into(),
        truncated: false,
    }));
    f.fs.changed();
    eventually("the append", || f.texts("conn").len() == 2).await;
    // The viewer's own copy was cut at the start, and an append does not undo that.
    assert_eq!(pushes(&f.sink, "conn").pop().unwrap()["truncated"], true);

    script.set_fallback(None);
    f.watch("late");
    eventually("the late snapshot", || !f.texts("late").is_empty()).await;
    let late = pushes(&f.sink, "late").pop().unwrap();
    assert_eq!(late["text"], "headtail");
    assert_eq!(late["truncated"], true);
    assert_eq!(late["endOffset"], 900_004);
}

#[tokio::test]
async fn keeps_only_the_newest_200000_characters_for_a_late_viewer() {
    let big = format!("{}{}", "a".repeat(150_000), "b".repeat(150_000));
    let script = Script::answering(update(&big));
    let f = fake(vec![script.clone()]);
    f.watch("conn");
    eventually("the snapshot", || !f.texts("conn").is_empty()).await;
    // The first viewer got the update as the reader made it; the entry kept the tail.
    script.set_fallback(None);
    f.watch("late");
    eventually("the late snapshot", || !f.texts("late").is_empty()).await;
    let late = pushes(&f.sink, "late").pop().unwrap();
    let text = late["text"].as_str().unwrap();
    assert_eq!(text.len(), 200_000);
    assert!(text.ends_with("bbb") && text.starts_with("aaa"));
    assert_eq!(late["truncated"], true);
}

#[test]
fn the_payload_has_the_keys_in_the_order_node_built_them() {
    let fields = push_fields("/x.output", "append", 7, 8, "!", false);
    let keys: Vec<&String> = fields.keys().collect();
    assert_eq!(
        keys,
        [
            "outputFile",
            "kind",
            "offset",
            "endOffset",
            "text",
            "truncated"
        ]
    );
}

// --- a watch that is prepared before it is made ---------------------------------------------

#[tokio::test]
async fn a_watch_withdrawn_before_it_is_carried_out_is_never_made() {
    let f = fake(vec![Script::answering(update("x"))]);
    let intent = f.watchers.intend("conn", "/task.output");
    // The viewer unmounted while the roots were still being found.
    f.unwatch("conn");
    f.watchers.watch_intended(intent, &f.roots, |_| true);
    assert_eq!(f.watchers.watched_files(), 0);
    pause(150).await;
    assert_eq!(f.fs.starts(), 0);
    assert!(f.texts("conn").is_empty());
}

#[tokio::test]
async fn a_newer_request_replaces_an_older_one_for_the_same_window_and_file() {
    let f = fake(vec![Script::answering(update("x"))]);
    let older = f.watchers.intend("conn", "/task.output");
    let newer = f.watchers.intend("conn", "/task.output");
    f.watchers.watch_intended(older, &f.roots, |_| true);
    assert_eq!(f.watchers.watched_files(), 0, "the older request is stale");
    f.watchers.watch_intended(newer, &f.roots, |_| true);
    assert_eq!(f.watchers.watched_files(), 1);
    eventually("the snapshot", || f.texts("conn") == ["x"]).await;
}

#[tokio::test]
async fn a_pending_watch_is_withdrawn_when_its_window_closes() {
    let f = fake(vec![Script::answering(update("x"))]);
    let intent = f.watchers.intend("conn", "/task.output");
    f.watchers.unwatch_all_for_connection("conn");
    f.watchers.watch_intended(intent, &f.roots, |_| true);
    assert_eq!(f.watchers.watched_files(), 0);
}

#[tokio::test]
async fn a_watch_for_a_window_that_is_already_gone_is_not_made() {
    let f = fake(vec![Script::answering(update("x"))]);
    let intent = f.watchers.intend("conn", "/task.output");
    f.watchers.watch_intended(intent, &f.roots, |_| false);
    assert_eq!(f.watchers.watched_files(), 0);
    // Nothing is left to be released later, and a later request of the same window works.
    f.watch("conn");
    assert_eq!(f.watchers.watched_files(), 1);
}
