//! Logging to `~/.ai-bridge/logs/`.
//!
//! * `desktop.log`: the Rust side (everything except the webview's console);
//! * `webview.log`: the webview's console, shipped over IPC as `LOG_BATCH` and written by the core
//!   under the tracing target `webview`.
//!
//! Each file rotates by size (5 MB) and keeps the last three rotations (`desktop.log.1` ..
//! `desktop.log.3`), so the folder stays bounded without a cleanup job. In a debug build the Rust
//! lines also go to stderr. The level of the Rust side is `info`, or whatever `AI_BRIDGE_LOG` says
//! (`AI_BRIDGE_LOG=debug`, `AI_BRIDGE_LOG=ai_bridge_core=trace,info`).
//!
//! The webview's lines are not subject to that level. `Logger.handleWebViewLogs` wrote every entry
//! the page sent, `debug` and `log` included, and so does `webview.log`: the page already chose what
//! to log, and a debug line that was filtered out here could not be recovered when a bug report
//! needed it. They are written in the line format of Node's `server.log` (`logging.md`):
//!
//! ```text
//! 2026-03-13T14:31:00.345Z LOG [webview][abc123] SessionDropdown rendered
//! ```
//!
//! with the page's own timestamp, the console level (`LOG`, `INFO`, `WARN`, `ERROR`, `DEBUG`), the
//! source, and the session id when the page had one.

use ai_bridge_core::time::{iso_from_millis, iso_now};
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::filter::{filter_fn, EnvFilter};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::{fmt, Layer};

/// The tracing target the core uses for the webview's console lines.
pub const WEBVIEW_TARGET: &str = "webview";

const MAX_BYTES: u64 = 5 * 1024 * 1024;
const KEEP_ROTATIONS: usize = 3;

/// An append-only log file that rotates when it would grow past `max_bytes`.
pub struct RotatingFile {
    path: PathBuf,
    max_bytes: u64,
    keep: usize,
    inner: Mutex<Inner>,
}

struct Inner {
    file: File,
    size: u64,
}

impl RotatingFile {
    pub fn open(path: impl Into<PathBuf>, max_bytes: u64, keep: usize) -> io::Result<Self> {
        let path = path.into();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let size = file.metadata().map(|m| m.len()).unwrap_or(0);
        Ok(Self {
            path,
            max_bytes,
            keep,
            inner: Mutex::new(Inner { file, size }),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn rotated(&self, n: usize) -> PathBuf {
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".{n}"));
        self.path.with_file_name(name)
    }

    /// `x.log.2 -> x.log.3`, `x.log.1 -> x.log.2`, `x.log -> x.log.1`, then a fresh `x.log`.
    /// A rename that fails (another program has the file open) leaves the current file in place:
    /// better a large log than a lost line.
    fn rotate(&self, inner: &mut Inner) {
        if self.keep == 0 {
            if inner.file.set_len(0).is_ok() {
                inner.size = 0;
            }
            return;
        }
        let _ = fs::remove_file(self.rotated(self.keep));
        for n in (1..self.keep).rev() {
            let _ = fs::rename(self.rotated(n), self.rotated(n + 1));
        }
        if fs::rename(&self.path, self.rotated(1)).is_err() {
            return;
        }
        if let Ok(file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            inner.file = file;
            inner.size = 0;
        }
    }

    fn write_line(&self, buf: &[u8]) -> io::Result<usize> {
        let mut inner = self.lock();
        if inner.size > 0 && inner.size + buf.len() as u64 > self.max_bytes {
            self.rotate(&mut inner);
        }
        let written = inner.file.write(buf)?;
        inner.size += written as u64;
        Ok(written)
    }
}

impl Write for &RotatingFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.write_line(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.lock().file.flush()
    }
}

/// What the Rust side logs when `AI_BRIDGE_LOG` is not set.
const DEFAULT_DIRECTIVES: &str = "info";

/// The level filter, built from `AI_BRIDGE_LOG`'s text (or the default).
///
/// The webview target is switched fully on whatever the text says, so `AI_BRIDGE_LOG=warn` quiets
/// the Rust side without silencing what the page logged: the page's entries are filtered by the
/// page, not here. (A directive for the target in the text is replaced by this one.)
fn env_filter_from(spec: Option<&str>) -> EnvFilter {
    let base = spec
        .and_then(|text| EnvFilter::try_new(text).ok())
        .unwrap_or_else(|| EnvFilter::new(DEFAULT_DIRECTIVES));
    base.add_directive(
        format!("{WEBVIEW_TARGET}=trace")
            .parse()
            .expect("a valid directive"),
    )
}

fn env_filter() -> EnvFilter {
    env_filter_from(std::env::var("AI_BRIDGE_LOG").ok().as_deref())
}

/// The fields of one webview event, as `handlers/logging.rs` in the core writes them (and as
/// `client_error` does, with a few more).
#[derive(Default)]
struct WebviewFields {
    message: String,
    /// `LOG`, `INFO`, `WARN`, `ERROR` or `DEBUG`: the word Node's logger printed.
    console_level: Option<String>,
    source: Option<String>,
    session: Option<String>,
    /// The page's `Date.now()`; 0 or absent means "use the arrival time".
    client_ts: Option<i64>,
    /// Every other field, as `name=value`, in the order given.
    extra: Vec<(String, String)>,
}

impl WebviewFields {
    fn text(&mut self, name: &str, value: &str) {
        match name {
            "message" => self.message = value.to_owned(),
            "console_level" => self.console_level = Some(value.to_owned()),
            "source" => self.source = Some(value.to_owned()),
            "session" => self.session = Some(value.to_owned()),
            other => self.extra.push((other.to_owned(), format!("{value:?}"))),
        }
    }
}

impl Visit for WebviewFields {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.text(field.name(), value);
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        match field.name() {
            "client_ts" => self.client_ts = Some(value),
            other => self.extra.push((other.to_owned(), value.to_string())),
        }
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        match field.name() {
            "client_ts" => self.client_ts = i64::try_from(value).ok(),
            other => self.extra.push((other.to_owned(), value.to_string())),
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        match field.name() {
            "message" => self.message = format!("{value:?}"),
            other => self.extra.push((other.to_owned(), format!("{value:?}"))),
        }
    }
}

/// One line of `webview.log`: `{ISO time} {LEVEL} [{source}][{session}] {message}`, the shape of
/// `Logger.formatLine`. Fields beyond the ones above (a `CLIENT_ERROR`'s stack, say) follow the
/// message as ` name=value`.
fn webview_line(
    fields: &WebviewFields,
    tracing_level: tracing::Level,
    now: impl Fn() -> String,
) -> String {
    let time = match fields.client_ts {
        Some(ms) if ms > 0 => iso_from_millis(ms),
        _ => now(),
    };
    // An event that did not come from `LOG_BATCH` has no console level: its tracing level will do.
    let level = fields
        .console_level
        .as_deref()
        .unwrap_or(tracing_level.as_str());
    let source = fields
        .source
        .as_deref()
        .filter(|source| !source.is_empty())
        .unwrap_or("webview");
    let mut line = format!("{time} {level} [{source}]");
    if let Some(session) = fields.session.as_deref().filter(|id| !id.is_empty()) {
        let _ = write!(line, "[{session}]");
    }
    line.push(' ');
    line.push_str(&fields.message);
    for (name, value) in &fields.extra {
        let _ = write!(line, " {name}={value}");
    }
    line.push('\n');
    line
}

/// The event format of the `webview.log` layer.
struct WebviewLine;

impl<S, N> FormatEvent<S, N> for WebviewLine
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        _ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> std::fmt::Result {
        let mut fields = WebviewFields::default();
        event.record(&mut fields);
        writer.write_str(&webview_line(&fields, *event.metadata().level(), iso_now))
    }
}

/// The subscriber: the Rust side to `desktop` (and stderr in a debug build), the webview target
/// to `webview`, each file only when it could be opened.
fn build_subscriber(
    desktop: Option<Arc<RotatingFile>>,
    webview: Option<Arc<RotatingFile>>,
    stderr: bool,
    filter: EnvFilter,
) -> impl Subscriber + Send + Sync + 'static {
    let desktop_layer = desktop.map(|file| {
        fmt::layer()
            .with_ansi(false)
            .with_writer(file)
            .with_filter(filter_fn(|meta| meta.target() != WEBVIEW_TARGET))
    });
    let webview_layer = webview.map(|file| {
        fmt::layer()
            .event_format(WebviewLine)
            .with_writer(file)
            .with_filter(filter_fn(|meta| meta.target() == WEBVIEW_TARGET))
    });
    // A debug build (or `tauri dev`) is run from a terminal: show the Rust side there too.
    let stderr_layer = stderr.then(|| {
        fmt::layer()
            .with_writer(io::stderr)
            .with_filter(filter_fn(|meta| meta.target() != WEBVIEW_TARGET))
    });
    tracing_subscriber::registry()
        .with(filter)
        .with(desktop_layer)
        .with(webview_layer)
        .with(stderr_layer)
}

/// Install the global subscriber. Never fails the app: without a writable log folder the app runs
/// with stderr logging only.
pub fn init(logs_dir: &Path) {
    let open = |name: &str| {
        RotatingFile::open(logs_dir.join(name), MAX_BYTES, KEEP_ROTATIONS).map(Arc::new)
    };

    let desktop = open("desktop.log");
    let webview = open("webview.log");

    if let Err(error) = desktop.as_ref() {
        eprintln!(
            "could not open {}: {error}",
            logs_dir.join("desktop.log").display()
        );
    }
    let subscriber = build_subscriber(
        desktop.ok(),
        webview.ok(),
        cfg!(debug_assertions),
        env_filter(),
    );
    if tracing::subscriber::set_global_default(subscriber).is_ok() {
        tracing::info!(version = env!("CARGO_PKG_VERSION"), dir = %logs_dir.display(), "AI Bridge Desktop starting");
    }
}

/// Panics are logged (with their location) before the default hook prints them.
pub fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "non-string panic payload".to_owned());
        tracing::error!(%location, "panic: {message}");
        default(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn files(dir: &Path) -> (Arc<RotatingFile>, Arc<RotatingFile>) {
        let open = |name: &str| Arc::new(RotatingFile::open(dir.join(name), 1 << 20, 1).unwrap());
        (open("desktop.log"), open("webview.log"))
    }

    fn read(dir: &Path, name: &str) -> String {
        fs::read_to_string(dir.join(name)).unwrap()
    }

    // The bug: with the default `info` filter every debug line the page logged was dropped before
    // it reached webview.log. Node wrote them all.
    #[test]
    fn the_webview_log_keeps_debug_lines_under_the_default_filter() {
        let dir = tempfile::tempdir().unwrap();
        let (desktop, webview) = files(dir.path());
        let subscriber =
            build_subscriber(Some(desktop), Some(webview), false, env_filter_from(None));
        tracing::subscriber::with_default(subscriber, || {
            tracing::debug!(target: "webview", console_level = "DEBUG", source = "webview", session = "", client_ts = 1_730_000_000_000_i64, "a debug line");
            tracing::info!(target: "webview", console_level = "LOG", source = "webview", session = "s1", client_ts = 1_730_000_000_001_i64, "a log line");
            tracing::debug!("a debug line of the Rust side");
            tracing::info!("an info line of the Rust side");
        });
        assert_eq!(
            read(dir.path(), "webview.log"),
            "2024-10-27T03:33:20.000Z DEBUG [webview] a debug line\n\
             2024-10-27T03:33:20.001Z LOG [webview][s1] a log line\n"
        );
        // The Rust side is still held to its level, and the two files do not mix.
        let desktop_log = read(dir.path(), "desktop.log");
        assert!(desktop_log.contains("an info line of the Rust side"));
        assert!(!desktop_log.contains("debug line"));
        assert!(!desktop_log.contains("a log line"));
    }

    #[test]
    fn a_quiet_ai_bridge_log_does_not_silence_the_page() {
        let dir = tempfile::tempdir().unwrap();
        let (desktop, webview) = files(dir.path());
        let subscriber = build_subscriber(
            Some(desktop),
            Some(webview),
            false,
            env_filter_from(Some("error")),
        );
        tracing::subscriber::with_default(subscriber, || {
            tracing::debug!(target: "webview", console_level = "DEBUG", source = "webview", session = "", client_ts = 0_i64, "still here");
            tracing::warn!("a warning of the Rust side");
        });
        assert!(read(dir.path(), "webview.log").contains(" DEBUG [webview] still here\n"));
        assert_eq!(read(dir.path(), "desktop.log"), "");
    }

    #[test]
    fn a_filter_text_that_does_not_parse_falls_back_to_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let (desktop, webview) = files(dir.path());
        let subscriber = build_subscriber(
            Some(desktop),
            Some(webview),
            false,
            env_filter_from(Some("info,foo=notalevel")),
        );
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!("kept");
            tracing::debug!("not kept");
        });
        let log = read(dir.path(), "desktop.log");
        assert!(log.contains("kept") && !log.contains("not kept"));
    }

    #[test]
    fn a_missing_log_file_does_not_stop_the_other_one() {
        let dir = tempfile::tempdir().unwrap();
        let (desktop, _) = files(dir.path());
        let subscriber = build_subscriber(Some(desktop), None, false, env_filter_from(None));
        tracing::subscriber::with_default(subscriber, || {
            tracing::debug!(target: "webview", console_level = "DEBUG", source = "webview", session = "", client_ts = 0_i64, "nowhere to go");
            tracing::info!("to the desktop log");
        });
        let log = read(dir.path(), "desktop.log");
        assert!(log.contains("to the desktop log") && !log.contains("nowhere to go"));
    }

    fn fields(level: &str, source: &str, session: &str, ts: i64, message: &str) -> WebviewFields {
        WebviewFields {
            message: message.to_owned(),
            console_level: Some(level.to_owned()),
            source: Some(source.to_owned()),
            session: Some(session.to_owned()),
            client_ts: Some(ts),
            extra: Vec::new(),
        }
    }

    #[test]
    fn a_webview_line_has_the_shape_of_the_node_server_log() {
        let now = || "NOW".to_owned();
        let line = |f: &WebviewFields| webview_line(f, tracing::Level::INFO, now);
        assert_eq!(
            line(&fields(
                "LOG",
                "webview",
                "abc123",
                1_730_000_000_345,
                "SessionDropdown rendered"
            )),
            "2024-10-27T03:33:20.345Z LOG [webview][abc123] SessionDropdown rendered\n"
        );
        // No session: no second bracket. No page timestamp: the arrival time.
        assert_eq!(
            line(&fields("WARN", "webview", "", 0, "careful")),
            "NOW WARN [webview] careful\n"
        );
        // A message with newlines is written as it came (Node did not touch it either).
        assert_eq!(
            line(&fields("ERROR", "webview", "", 0, "a\nb")),
            "NOW ERROR [webview] a\nb\n"
        );
    }

    #[test]
    fn an_event_without_a_console_level_uses_its_tracing_level_and_shows_its_extra_fields() {
        let mut f = WebviewFields {
            message: "Unknown client error".to_owned(),
            source: Some("render".to_owned()),
            ..WebviewFields::default()
        };
        f.extra
            .push(("origin".to_owned(), "\"webview\"".to_owned()));
        f.extra.push(("dropped".to_owned(), "5".to_owned()));
        assert_eq!(
            webview_line(&f, tracing::Level::ERROR, || "NOW".to_owned()),
            "NOW ERROR [render] Unknown client error origin=\"webview\" dropped=5\n"
        );
        // Nothing says where it came from: the page.
        let bare = WebviewFields::default();
        assert_eq!(
            webview_line(&bare, tracing::Level::WARN, || "NOW".to_owned()),
            "NOW WARN [webview] \n"
        );
    }

    #[test]
    fn a_client_error_event_is_written_with_its_structured_fields() {
        let dir = tempfile::tempdir().unwrap();
        let (desktop, webview) = files(dir.path());
        let subscriber =
            build_subscriber(Some(desktop), Some(webview), false, env_filter_from(None));
        tracing::subscriber::with_default(subscriber, || {
            tracing::error!(target: "webview", connection = "main", source = "render", stack = "at x", "boom");
        });
        let log = read(dir.path(), "webview.log");
        assert!(log.contains(" ERROR [render] boom "), "{log}");
        assert!(
            log.contains("connection=\"main\"") && log.contains("stack=\"at x\""),
            "{log}"
        );
        assert_eq!(read(dir.path(), "desktop.log"), "");
    }

    #[test]
    fn appends_to_an_existing_file_and_keeps_its_size() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("desktop.log");
        fs::write(&path, "old\n").unwrap();
        let log = RotatingFile::open(&path, 1024, 3).unwrap();
        (&log).write_all(b"new\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "old\nnew\n");
    }

    #[test]
    fn rotates_when_the_next_line_would_pass_the_limit_and_keeps_a_few() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("desktop.log");
        let log = RotatingFile::open(&path, 20, 2).unwrap();
        for i in 0..8 {
            (&log)
                .write_all(format!("line-{i:04}\n").as_bytes())
                .unwrap(); // 10 bytes
        }
        // 2 lines per file: the newest two are in desktop.log, older ones in .1 and .2; the rest are gone.
        assert_eq!(
            names(dir.path()),
            vec!["desktop.log", "desktop.log.1", "desktop.log.2"]
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "line-0006\nline-0007\n");
        assert_eq!(
            fs::read_to_string(dir.path().join("desktop.log.1")).unwrap(),
            "line-0004\nline-0005\n"
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("desktop.log.2")).unwrap(),
            "line-0002\nline-0003\n"
        );
    }

    #[test]
    fn a_single_line_longer_than_the_limit_is_still_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("desktop.log");
        let log = RotatingFile::open(&path, 8, 1).unwrap();
        (&log)
            .write_all(b"a line much longer than the limit\n")
            .unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "a line much longer than the limit\n"
        );
    }

    #[test]
    fn creates_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a").join("b").join("desktop.log");
        RotatingFile::open(&path, 1024, 1).unwrap();
        assert!(path.exists());
    }
}
