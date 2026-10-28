//! A headless Chrome or Edge driven over the Chrome DevTools Protocol, for the web tools.
//!
//! Ports `backend/src/agent-tools/web/browser.ts`. The browser is the one already installed (every
//! Windows has Edge), so nothing is downloaded, and the protocol is its own documented one. It runs with
//! a throwaway profile and renders on the CPU (SwiftShader), so pages and shaders draw the same on a PC
//! without a GPU as on one with it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde_json::{json, Map, Value};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::{oneshot, watch, Notify};

use super::cdp::Cdp;
use crate::jsfmt::slice_utf16;

/// Where Chrome, Edge or Chromium may be installed, most likely first. `AI_BRIDGE_BROWSER` names one
/// outright. `platform` is Node's name for it (`win32`, `darwin`, `linux`); `env` looks a variable up.
pub fn browser_candidates(platform: &str, env: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    if let Some(over) = env("AI_BRIDGE_BROWSER")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
    {
        return vec![over];
    }
    if platform == "win32" {
        let roots: Vec<String> = [
            env("ProgramFiles").or_else(|| env("PROGRAMFILES")),
            env("ProgramFiles(x86)").or_else(|| env("PROGRAMFILES(X86)")),
            env("LOCALAPPDATA"),
        ]
        .into_iter()
        .flatten()
        .filter(|root| !root.is_empty())
        .collect();
        let apps: [&[&str]; 3] = [
            &["Google", "Chrome", "Application", "chrome.exe"],
            &["Microsoft", "Edge", "Application", "msedge.exe"],
            &["Chromium", "Application", "chrome.exe"],
        ];
        return apps
            .iter()
            .flat_map(|app| {
                roots.iter().map(move |root| {
                    format!("{}\\{}", root.trim_end_matches(['\\', '/']), app.join("\\"))
                })
            })
            .collect();
    }
    if platform == "darwin" {
        let apps = [
            "Google Chrome.app/Contents/MacOS/Google Chrome",
            "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "Chromium.app/Contents/MacOS/Chromium",
        ];
        let mut dirs = vec!["/Applications".to_string()];
        if let Some(home) = env("HOME").filter(|h| !h.is_empty()) {
            dirs.push(format!("{}/Applications", home.trim_end_matches('/')));
        }
        return apps
            .iter()
            .flat_map(|app| dirs.iter().map(move |dir| format!("{dir}/{app}")))
            .collect();
    }
    let names = [
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
        "microsoft-edge",
        "microsoft-edge-stable",
    ];
    let path = env("PATH").unwrap_or_default();
    let dirs: Vec<&str> = path.split(':').filter(|d| !d.is_empty()).collect();
    names
        .iter()
        .flat_map(|name| {
            dirs.iter()
                .map(move |dir| format!("{}/{name}", dir.trim_end_matches('/')))
        })
        .collect()
}

/// Node's `process.platform` for this build.
pub fn platform() -> &'static str {
    if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    }
}

fn real_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

pub fn find_browser() -> Option<String> {
    browser_candidates(platform(), &real_env)
        .into_iter()
        .find(|path| Path::new(path).exists())
}

/// The environment variable the browser must be given back, if any. On Windows, Chrome and Edge refuse
/// remote debugging ("requires a non-default data directory") when USERPROFILE is not the account's own
/// profile folder, as when a tool runs the agent with a home of its own; the browser gets the account's
/// folder back. `Some(folder)` is the `USERPROFILE` to start it with.
pub fn browser_env(
    env: &dyn Fn(&str) -> Option<String>,
    platform: &str,
    account_home: &dyn Fn() -> Option<String>,
) -> Option<String> {
    if platform != "win32" {
        return None;
    }
    let home = account_home().filter(|h| !h.is_empty())?;
    (env("USERPROFILE").as_deref() != Some(home.as_str())).then_some(home)
}

/// The last lines the browser wrote, plain messages before its `[pid:tid:...]` log lines, for an error.
pub fn browser_said(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let plain: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|l| !l.starts_with('[') && !l.starts_with("DevTools listening"))
        .collect();
    let chosen = if plain.is_empty() { &lines } else { &plain };
    let said = chosen[chosen.len().saturating_sub(3)..].join(" ");
    if said.is_empty() {
        String::new()
    } else {
        format!("; the browser said: {said}")
    }
}

/// A `Page.navigate` error in words, with the likely cause for the common ones.
pub fn navigation_error(url: &str, error_text: &str) -> String {
    if error_text.contains("ERR_CONNECTION_REFUSED") {
        return format!(
            "Nothing answers at {url} ({error_text}). Is the dev server running, and on this port?"
        );
    }
    if error_text.contains("ERR_NAME_NOT_RESOLVED") {
        return format!("The host of {url} was not found ({error_text}).");
    }
    if error_text.contains("ERR_FILE_NOT_FOUND") {
        return format!("There is no file at {url} ({error_text}).");
    }
    format!("Could not open {url}: {error_text}.")
}

// --- Processes ------------------------------------------------------------------------------------

#[cfg(windows)]
fn is_alive(pid: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED};
    use windows::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    const STILL_ACTIVE: u32 = 259;
    // SAFETY: the handle is closed; the exit code is read into a local.
    unsafe {
        match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(handle) => {
                let mut code = 0u32;
                let alive = GetExitCodeProcess(handle, &mut code)
                    .map(|_| code == STILL_ACTIVE)
                    .unwrap_or(true);
                let _ = CloseHandle(handle);
                alive
            }
            // A process of another account or an elevated one cannot be opened; it exists.
            Err(_) => GetLastError() == ERROR_ACCESS_DENIED,
        }
    }
}

#[cfg(unix)]
fn is_alive(pid: u32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    let result = unsafe { libc::kill(pid as libc::pid_t, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Ends a process outright; true when it was asked to end.
#[cfg(windows)]
pub fn kill_pid(pid: u32) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
    // SAFETY: the handle is closed.
    unsafe {
        match OpenProcess(PROCESS_TERMINATE, false, pid) {
            Ok(handle) => {
                let ended = TerminateProcess(handle, 1).is_ok();
                let _ = CloseHandle(handle);
                ended
            }
            Err(_) => false,
        }
    }
}

#[cfg(unix)]
pub fn kill_pid(pid: u32) -> bool {
    // SAFETY: a signal to a process id.
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) == 0 }
}

/// Throwaway profiles are named after the process that owns them: ai-bridge-browser-<pid>-<random>.
const PROFILE_PREFIX: &str = "ai-bridge-browser-";

/// The owner's process id in a throwaway profile's name.
fn profile_owner(name: &str) -> Option<u32> {
    let rest = name.strip_prefix(PROFILE_PREFIX)?;
    let (digits, _) = rest.split_once('-')?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

/// Removes the profiles of servers that are gone. A chat's process tree is killed outright when the
/// chat closes, so its server has no chance to remove its own; one still in use is left alone (and on
/// Windows, locked anyway). Returns the names removed.
pub async fn remove_orphan_profiles(
    dir: &Path,
    alive: &(dyn Fn(u32) -> bool + Sync),
) -> Vec<String> {
    let mut names: Vec<String> = match std::fs::read_dir(dir) {
        Ok(entries) => entries
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect(),
        Err(_) => return Vec::new(),
    };
    names.sort();
    let orphans: Vec<String> = names
        .into_iter()
        .filter(|name| {
            profile_owner(name).is_some_and(|pid| pid != std::process::id() && !alive(pid))
        })
        .collect();
    for name in &orphans {
        let path = dir.join(name);
        let _ = tokio::task::spawn_blocking(move || std::fs::remove_dir_all(path)).await;
    }
    orphans
}

async fn remove_profile(profile: &Path) {
    for _ in 0..6 {
        if !profile.exists() || std::fs::remove_dir_all(profile).is_ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Waits for the DevToolsActivePort file a browser started with --remote-debugging-port=0 writes.
async fn read_endpoint(profile: &Path, timeout: Duration) -> Result<String, String> {
    let file = profile.join("DevToolsActivePort");
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let text = tokio::fs::read_to_string(&file).await.unwrap_or_default();
        let lines: Vec<&str> = text.split('\n').map(str::trim).collect();
        if let [port, path, ..] = lines.as_slice() {
            if !port.is_empty()
                && port.bytes().all(|b| b.is_ascii_digit())
                && path.starts_with("/devtools/browser/")
            {
                return Ok(format!("ws://127.0.0.1:{port}{path}"));
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Err(format!(
        "the browser did not open its DevTools port in {} s",
        timeout.as_secs()
    ))
}

// --- Pages ----------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct ConsoleEntry {
    pub level: String,
    pub text: String,
    /// url:line:column, when the browser says where.
    pub where_: Option<String>,
}

const MAX_LOG: usize = 300;

#[derive(Default)]
struct PageState {
    /// Console messages, uncaught errors and failed requests since the last navigation.
    log: Mutex<Vec<ConsoleEntry>>,
    /// HTTP status of the main document of the last navigation.
    document_status: Mutex<Option<u16>>,
    inflight: Mutex<HashSet<String>>,
    request_urls: Mutex<HashMap<String, String>>,
    last_network: Mutex<Option<Instant>>,
}

impl PageState {
    fn record(&self, entry: ConsoleEntry) {
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        log.push(ConsoleEntry {
            text: slice_utf16(&entry.text, 2000),
            ..entry
        });
        if log.len() > MAX_LOG {
            log.remove(0);
        }
    }

    fn touch(&self) {
        *self.last_network.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }
}

/// `url:line:column` (1-based) when the browser names a url.
fn where_of(url: Option<&str>, line: Option<i64>, column: Option<i64>) -> Option<String> {
    let url = url.filter(|u| !u.is_empty())?;
    Some(format!(
        "{url}{}{}",
        line.map_or(String::new(), |l| format!(":{}", l + 1)),
        column.map_or(String::new(), |c| format!(":{}", c + 1))
    ))
}

fn str_at<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// A one-shot wait for a page event that is registered before the command that causes it.
pub struct EventWait {
    cdp: Arc<Cdp>,
    listener: u64,
    rx: oneshot::Receiver<()>,
}

impl EventWait {
    /// True when the event came before the timeout.
    pub async fn wait(mut self, timeout: Duration) -> bool {
        matches!(
            tokio::time::timeout(timeout, &mut self.rx).await,
            Ok(Ok(()))
        )
    }
}

impl Drop for EventWait {
    fn drop(&mut self) {
        self.cdp.off(self.listener);
    }
}

/// A rectangle of the page, in CSS pixels from its top-left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clip {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// One tab, attached with its own CDP session.
pub struct Page {
    cdp: Arc<Cdp>,
    pub target_id: String,
    session_id: String,
    state: Arc<PageState>,
    listeners: Mutex<Vec<u64>>,
}

impl Page {
    pub async fn create(cdp: Arc<Cdp>, width: u32, height: u32) -> Result<Page, String> {
        let created = cdp
            .send(
                "Target.createTarget",
                json!({ "url": "about:blank" }),
                None,
                DEFAULT_TIMEOUT,
            )
            .await?;
        let target_id = str_at(&created, "targetId")
            .ok_or("Target.createTarget returned no targetId")?
            .to_string();
        let attached = cdp
            .send(
                "Target.attachToTarget",
                json!({ "targetId": target_id, "flatten": true }),
                None,
                DEFAULT_TIMEOUT,
            )
            .await?;
        let session_id = str_at(&attached, "sessionId")
            .ok_or("Target.attachToTarget returned no sessionId")?
            .to_string();
        let page = Page {
            cdp,
            target_id,
            session_id,
            state: Arc::new(PageState::default()),
            listeners: Mutex::new(Vec::new()),
        };
        page.listen();
        tokio::try_join!(
            page.send("Page.enable", json!({}), DEFAULT_TIMEOUT),
            page.send("Runtime.enable", json!({}), DEFAULT_TIMEOUT),
            page.send("Network.enable", json!({}), DEFAULT_TIMEOUT),
            page.send("Log.enable", json!({}), DEFAULT_TIMEOUT),
            // A page reloaded after an edit must not come from the cache.
            page.send(
                "Network.setCacheDisabled",
                json!({ "cacheDisabled": true }),
                DEFAULT_TIMEOUT
            ),
        )?;
        page.set_viewport(width, height).await?;
        Ok(page)
    }

    pub async fn send(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        self.cdp
            .send(method, params, Some(&self.session_id), timeout)
            .await
    }

    // CDP event parameters are JSON the browser sends; each listener names the fields it reads.
    fn on(&self, method: &str, handler: impl Fn(&Value) + Send + Sync + 'static) {
        let session = self.session_id.clone();
        let id = self.cdp.on(
            method,
            Arc::new(move |params, from| {
                if from == Some(session.as_str()) {
                    handler(params);
                }
            }),
        );
        self.listeners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(id);
    }

    fn listen(&self) {
        let state = self.state.clone();
        self.on("Runtime.consoleAPICalled", move |p| {
            let text = p
                .get("args")
                .and_then(Value::as_array)
                .map(|args| {
                    args.iter()
                        .map(|arg| match arg.get("value") {
                            Some(Value::String(s)) => s.clone(),
                            Some(value) => value.to_string(),
                            None => str_at(arg, "unserializableValue")
                                .or_else(|| str_at(arg, "description"))
                                .unwrap_or("")
                                .to_string(),
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            let frame = p
                .get("stackTrace")
                .and_then(|s| s.get("callFrames"))
                .and_then(|f| f.get(0));
            let kind = str_at(p, "type").unwrap_or("log");
            state.record(ConsoleEntry {
                level: if kind == "warning" {
                    "warn".to_string()
                } else {
                    kind.to_string()
                },
                text,
                where_: where_of(
                    frame.and_then(|f| str_at(f, "url")),
                    frame
                        .and_then(|f| f.get("lineNumber"))
                        .and_then(Value::as_i64),
                    frame
                        .and_then(|f| f.get("columnNumber"))
                        .and_then(Value::as_i64),
                ),
            });
        });
        let state = self.state.clone();
        self.on("Runtime.exceptionThrown", move |p| {
            let Some(d) = p.get("exceptionDetails") else {
                return;
            };
            let text = d
                .get("exception")
                .and_then(|e| str_at(e, "description"))
                .or_else(|| str_at(d, "text"))
                .unwrap_or("");
            state.record(ConsoleEntry {
                level: "error".to_string(),
                text: text.to_string(),
                where_: where_of(
                    str_at(d, "url"),
                    d.get("lineNumber").and_then(Value::as_i64),
                    d.get("columnNumber").and_then(Value::as_i64),
                ),
            });
        });
        let state = self.state.clone();
        self.on("Log.entryAdded", move |p| {
            let Some(entry) = p.get("entry") else { return };
            let (source, level) = (
                str_at(entry, "source").unwrap_or(""),
                str_at(entry, "level").unwrap_or(""),
            );
            // Network failures come from the Network events below, with their URL.
            if source == "network" || source == "violation" || level == "verbose" {
                return;
            }
            state.record(ConsoleEntry {
                level: if level == "warning" {
                    "warn".to_string()
                } else {
                    level.to_string()
                },
                text: str_at(entry, "text").unwrap_or("").to_string(),
                where_: where_of(
                    str_at(entry, "url"),
                    entry.get("lineNumber").and_then(Value::as_i64),
                    None,
                ),
            });
        });
        let state = self.state.clone();
        self.on("Network.requestWillBeSent", move |p| {
            let id = str_at(p, "requestId").unwrap_or("").to_string();
            state
                .inflight
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.clone());
            let url = p
                .get("request")
                .and_then(|r| str_at(r, "url"))
                .unwrap_or("")
                .to_string();
            state
                .request_urls
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id, url);
            state.touch();
        });
        let state = self.state.clone();
        self.on("Network.responseReceived", move |p| {
            let Some(response) = p.get("response") else {
                return;
            };
            let status = response.get("status").and_then(Value::as_u64).unwrap_or(0);
            if str_at(p, "type") == Some("Document") {
                let mut document = state
                    .document_status
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                if document.is_none() {
                    *document = Some(status as u16);
                }
            }
            if status >= 400 {
                let status_text = str_at(response, "statusText")
                    .filter(|t| !t.is_empty())
                    .map_or(String::new(), |t| format!(" {t}"));
                state.record(ConsoleEntry {
                    level: "error".to_string(),
                    text: format!(
                        "HTTP {status}{status_text} for {}",
                        str_at(response, "url").unwrap_or("")
                    ),
                    where_: None,
                });
            }
        });
        let state = self.state.clone();
        self.on("Network.loadingFinished", move |p| {
            state
                .inflight
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(str_at(p, "requestId").unwrap_or(""));
            state.touch();
        });
        let state = self.state.clone();
        self.on("Network.loadingFailed", move |p| {
            let id = str_at(p, "requestId").unwrap_or("");
            state
                .inflight
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(id);
            state.touch();
            if p.get("canceled").and_then(Value::as_bool) != Some(true) {
                let url = state
                    .request_urls
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(id)
                    .cloned();
                state.record(ConsoleEntry {
                    level: "error".to_string(),
                    text: format!(
                        "{} for {}",
                        str_at(p, "errorText").unwrap_or(""),
                        url.as_deref().unwrap_or("a request")
                    ),
                    where_: None,
                });
            }
        });
    }

    /// The console messages, uncaught errors and failed requests since the last navigation.
    pub fn log(&self) -> Vec<ConsoleEntry> {
        self.state
            .log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn log_len(&self) -> usize {
        self.state
            .log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }

    /// The entries after the first `since`.
    pub fn log_since(&self, since: usize) -> Vec<ConsoleEntry> {
        let log = self.state.log.lock().unwrap_or_else(|e| e.into_inner());
        log.iter().skip(since).cloned().collect()
    }

    pub fn document_status(&self) -> Option<u16> {
        *self
            .state
            .document_status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    pub async fn set_viewport(&self, width: u32, height: u32) -> Result<(), String> {
        self.send(
            "Emulation.setDeviceMetricsOverride",
            json!({ "width": width, "height": height, "deviceScaleFactor": 1, "mobile": false }),
            DEFAULT_TIMEOUT,
        )
        .await
        .map(|_| ())
    }

    /// Starts waiting for a page event; the wait is over when [`EventWait::wait`] says so.
    pub fn wait_for(&self, method: &str) -> EventWait {
        let (tx, rx) = oneshot::channel();
        let tx = Mutex::new(Some(tx));
        let session = self.session_id.clone();
        let listener = self.cdp.on(
            method,
            Arc::new(move |_, from| {
                if from == Some(session.as_str()) {
                    if let Some(tx) = tx.lock().unwrap_or_else(|e| e.into_inner()).take() {
                        let _ = tx.send(());
                    }
                }
            }),
        );
        EventWait {
            cdp: self.cdp.clone(),
            listener,
            rx,
        }
    }

    /// Until no request has been in flight for `quiet`, or `max` passed.
    pub async fn settle(&self, quiet: Duration, max: Duration) {
        let deadline = Instant::now() + max;
        while Instant::now() < deadline {
            let idle = self
                .state
                .inflight
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty();
            let last = *self
                .state
                .last_network
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if idle && last.is_none_or(|t| t.elapsed() >= quiet) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        // Let a framework paint what the last response changed.
        let _ = self
            .evaluate("new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(true))))", Duration::from_secs(5))
            .await;
    }

    /// Opens a URL and waits for it to load and go quiet. Returns whether the load event came before the
    /// timeout (a page can be usable before it does).
    pub async fn navigate(&self, url: &str, timeout: Duration) -> Result<bool, String> {
        self.state
            .log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        *self
            .state
            .document_status
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        self.state
            .inflight
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        let loaded = self.wait_for("Page.loadEventFired");
        let result = self
            .send("Page.navigate", json!({ "url": url }), timeout)
            .await?;
        if let Some(error) = str_at(&result, "errorText").filter(|e| !e.is_empty()) {
            return Err(navigation_error(url, error));
        }
        // A same-document navigation (a #hash) has no loader and no load event.
        let ok = if result.get("loaderId").is_some() {
            loaded.wait(timeout).await
        } else {
            true
        };
        self.settle(Duration::from_millis(500), Duration::from_secs(5))
            .await;
        Ok(ok)
    }

    /// Runs an expression in the page and gives back its JSON value; `None` for `undefined`.
    pub async fn evaluate(
        &self,
        expression: &str,
        timeout: Duration,
    ) -> Result<Option<Value>, String> {
        let result = self
            .send(
                "Runtime.evaluate",
                json!({ "expression": expression, "returnByValue": true, "awaitPromise": true, "userGesture": true }),
                timeout,
            )
            .await?;
        if let Some(details) = result.get("exceptionDetails") {
            return Err(details
                .get("exception")
                .and_then(|e| str_at(e, "description"))
                .or_else(|| str_at(details, "text"))
                .unwrap_or("")
                .to_string());
        }
        let r = result.get("result").cloned().unwrap_or(Value::Null);
        if let Some(value) = r.get("value") {
            return Ok(Some(value.clone()));
        }
        if let Some(unserializable) = str_at(&r, "unserializableValue") {
            return Ok(Some(Value::String(unserializable.to_string())));
        }
        if str_at(&r, "type") == Some("undefined") {
            return Ok(None);
        }
        Ok(str_at(&r, "description").map(|d| Value::String(d.to_string())))
    }

    /// Runs one of page_scripts' functions in the page with JSON arguments, and reads its answer as `T`.
    pub async fn call<T: DeserializeOwned>(
        &self,
        script: &str,
        args: Vec<Value>,
    ) -> Result<T, String> {
        self.call_within(DEFAULT_TIMEOUT, script, args).await
    }

    pub async fn call_within<T: DeserializeOwned>(
        &self,
        timeout: Duration,
        script: &str,
        args: Vec<Value>,
    ) -> Result<T, String> {
        // A compiler that keeps function names calls a __name helper inside the source, so the page gets one.
        let expression = format!(
            "(() => {{ const __name = (target) => target; return ({script})(...{}); }})()",
            Value::Array(args)
        );
        let value = self.evaluate(&expression, timeout).await?;
        serde_json::from_value(value.unwrap_or(Value::Null))
            .map_err(|error| format!("The page answered something unexpected: {error}"))
    }

    pub async fn click(&self, x: f64, y: f64) -> Result<(), String> {
        self.send(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseMoved", "x": x, "y": y }),
            DEFAULT_TIMEOUT,
        )
        .await?;
        self.send(
            "Input.dispatchMouseEvent",
            json!({ "type": "mousePressed", "x": x, "y": y, "button": "left", "buttons": 1, "clickCount": 1 }),
            DEFAULT_TIMEOUT,
        )
        .await?;
        self.send(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseReleased", "x": x, "y": y, "button": "left", "buttons": 0, "clickCount": 1 }),
            DEFAULT_TIMEOUT,
        )
        .await?;
        Ok(())
    }

    pub async fn insert_text(&self, text: &str) -> Result<(), String> {
        self.send("Input.insertText", json!({ "text": text }), DEFAULT_TIMEOUT)
            .await
            .map(|_| ())
    }

    pub async fn press_enter(&self) -> Result<(), String> {
        let key = |kind: &str, with_text: bool| {
            let mut event = json!({ "type": kind, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "nativeVirtualKeyCode": 13 });
            if with_text {
                event["text"] = json!("\r");
            }
            event
        };
        self.send(
            "Input.dispatchKeyEvent",
            key("keyDown", true),
            DEFAULT_TIMEOUT,
        )
        .await?;
        self.send(
            "Input.dispatchKeyEvent",
            key("keyUp", false),
            DEFAULT_TIMEOUT,
        )
        .await?;
        Ok(())
    }

    /// A PNG (base64) of the viewport, of a clip (CSS pixels from the page's top-left), or of the whole page.
    pub async fn screenshot(&self, clip: Option<Clip>, full_page: bool) -> Result<String, String> {
        let mut params = Map::new();
        params.insert("format".to_string(), json!("png"));
        if let Some(clip) = clip {
            params.insert("clip".to_string(), json!({ "x": clip.x, "y": clip.y, "width": clip.width, "height": clip.height, "scale": 1 }));
        }
        if full_page || clip.is_some() {
            params.insert("captureBeyondViewport".to_string(), json!(true));
        }
        if full_page && clip.is_none() {
            let metrics = self
                .send("Page.getLayoutMetrics", json!({}), DEFAULT_TIMEOUT)
                .await?;
            let size = &metrics["cssContentSize"];
            let (width, height) = (
                size["width"].as_f64().unwrap_or(0.0),
                size["height"].as_f64().unwrap_or(0.0),
            );
            params.insert(
                "clip".to_string(),
                json!({ "x": 0, "y": 0, "width": width.ceil(), "height": height.ceil().min(16_000.0), "scale": 1 }),
            );
        }
        let answer = self
            .send(
                "Page.captureScreenshot",
                Value::Object(params),
                Duration::from_secs(60),
            )
            .await?;
        Ok(str_at(&answer, "data").unwrap_or("").to_string())
    }

    pub async fn close(&self) {
        for id in self
            .listeners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
        {
            self.cdp.off(id);
        }
        let _ = self
            .cdp
            .send(
                "Target.closeTarget",
                json!({ "targetId": self.target_id }),
                None,
                Duration::from_secs(5),
            )
            .await;
    }
}

// --- The browser ----------------------------------------------------------------------------------

/// The browsers one [`WebTools`](super::server::WebTools) has started and that have not exited, by
/// process id: what the last resort of an exit ends ([`LiveBrowsers::kill_all`]), whichever state
/// the owner of a browser is in - one that is still starting, one that is being closed, one that
/// nobody holds any more.
///
/// One list per `WebTools`, not one for the process: the app has a single `WebTools`, so the exit
/// still reaches every browser, and tests that run side by side each have a list of their own to
/// end and to count (a list of the whole process moved with the browsers of every other test, and
/// the exit's last resort of one test ended the browsers of the others).
#[derive(Default)]
pub struct LiveBrowsers {
    list: Mutex<Vec<(u32, Arc<Notify>)>>,
}

impl LiveBrowsers {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn list(&self) -> std::sync::MutexGuard<'_, Vec<(u32, Arc<Notify>)>> {
        self.list.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn add(&self, pid: u32, kill: Arc<Notify>) {
        self.list().push((pid, kill));
    }

    fn remove(&self, pid: u32) {
        self.list().retain(|(live_pid, _)| *live_pid != pid);
    }

    /// End every browser in the list at once and without waiting. For the exit that could not wait
    /// for them.
    pub fn kill_all(&self) {
        let browsers: Vec<(u32, Arc<Notify>)> = self.list().clone();
        for (pid, notify) in browsers {
            notify.notify_one();
            kill_pid(pid);
        }
    }

    /// How many browsers of this list are still running.
    pub fn count(&self) -> usize {
        self.list().len()
    }

    /// Whether the browser with this process id is in the list (it has not exited).
    pub fn is_live(&self, pid: u32) -> bool {
        self.list().iter().any(|(live_pid, _)| *live_pid == pid)
    }
}

/// Ends a browser that is being started when the start is given up - its caller was dropped (the
/// client went away and the call was stopped) - and removes its throwaway profile. Nothing else
/// holds the browser then: the task that waits for it lives on, so a plain drop would leave it
/// running.
struct LaunchGuard {
    pid: Option<u32>,
    kill: Arc<Notify>,
    profile: PathBuf,
    armed: bool,
}

impl Drop for LaunchGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        self.kill.notify_one();
        if let Some(pid) = self.pid {
            kill_pid(pid);
        }
        // The browser may still hold files for a moment; what stays is swept at the next start.
        let _ = std::fs::remove_dir_all(&self.profile);
    }
}

/// The browser process: its id, whether it has exited (and with what code), and a way to end it.
struct BrowserProcess {
    pid: Option<u32>,
    exited: watch::Receiver<Option<Option<i32>>>,
    kill: Arc<Notify>,
}

impl BrowserProcess {
    fn spawn(
        mut child: tokio::process::Child,
        live: Arc<LiveBrowsers>,
    ) -> (BrowserProcess, Arc<Mutex<String>>) {
        let pid = child.id();
        let stderr = Arc::new(Mutex::new(String::new()));
        if let Some(mut pipe) = child.stderr.take() {
            let sink = stderr.clone();
            tokio::spawn(async move {
                let mut buffer = [0u8; 4096];
                while let Ok(n) = pipe.read(&mut buffer).await {
                    if n == 0 {
                        break;
                    }
                    let mut text = sink.lock().unwrap_or_else(|e| e.into_inner());
                    text.push_str(&String::from_utf8_lossy(&buffer[..n]));
                    if text.len() > 4000 {
                        let mut cut = text.len() - 4000;
                        while !text.is_char_boundary(cut) {
                            cut += 1;
                        }
                        text.drain(..cut);
                    }
                }
            });
        }
        let (tx, rx) = watch::channel(None);
        let kill = Arc::new(Notify::new());
        let killer = kill.clone();
        if let Some(pid) = pid {
            live.add(pid, kill.clone());
        }
        tokio::spawn(async move {
            let code = tokio::select! {
                status = child.wait() => status.ok().and_then(|s| s.code()),
                () = killer.notified() => {
                    let _ = child.start_kill();
                    child.wait().await.ok().and_then(|s| s.code())
                }
            };
            if let Some(pid) = pid {
                live.remove(pid);
            }
            let _ = tx.send(Some(code));
        });
        (
            BrowserProcess {
                pid,
                exited: rx,
                kill,
            },
            stderr,
        )
    }

    fn has_exited(&self) -> bool {
        self.exited.borrow().is_some()
    }

    /// Resolves with the exit code when the process ends.
    async fn wait_exit(&self) -> Option<i32> {
        let mut rx = self.exited.clone();
        loop {
            if let Some(code) = *rx.borrow() {
                return code;
            }
            if rx.changed().await.is_err() {
                return None;
            }
        }
    }
}

/// The headless browser process with its one DevTools connection.
pub struct Browser {
    process: BrowserProcess,
    pub cdp: Arc<Cdp>,
    profile: PathBuf,
    pub executable: String,
    pub version: String,
}

fn account_home() -> Option<String> {
    dirs::home_dir().map(|p| p.to_string_lossy().into_owned())
}

impl Browser {
    pub async fn launch(executable: &str, live: &Arc<LiveBrowsers>) -> Result<Browser, String> {
        remove_orphan_profiles(&std::env::temp_dir(), &is_alive).await;
        let random = uuid::Uuid::new_v4().simple().to_string();
        let profile = std::env::temp_dir().join(format!(
            "{PROFILE_PREFIX}{}-{}",
            std::process::id(),
            &random[..6]
        ));
        // Cookies and local storage will be in it: the owner's alone.
        crate::private_dir::create_private_dir_all(&profile)
            .map_err(|e| format!("could not create the browser profile: {e}"))?;
        let mut args: Vec<String> = [
            "--headless=new",
            "--remote-debugging-port=0",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-extensions",
            "--disable-sync",
            "--disable-background-networking",
            "--disable-component-update",
            "--mute-audio",
            // Render on the CPU, as a PC without a GPU does, so every machine draws alike.
            "--use-angle=swiftshader",
            "--enable-unsafe-swiftshader",
            // Compiled shaders would otherwise fill the throwaway profile.
            "--disable-gpu-shader-disk-cache",
        ]
        .iter()
        .map(|a| a.to_string())
        .collect();
        args.insert(2, format!("--user-data-dir={}", profile.display()));
        #[cfg(target_os = "linux")]
        {
            // SAFETY: a plain query of the effective user id.
            if unsafe { libc::geteuid() } == 0 {
                args.push("--no-sandbox".to_string());
            }
        }
        args.push("about:blank".to_string());

        let mut command = Command::new(executable);
        command
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(home) = browser_env(&real_env, platform(), &account_home) {
            command.env("USERPROFILE", home);
        }
        let child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                remove_profile(&profile).await;
                return Err(format!("could not start {executable}: {error}"));
            }
        };
        let (process, stderr) = BrowserProcess::spawn(child, live.clone());
        // Until the browser is up this call is its only owner.
        let mut guard = LaunchGuard {
            pid: process.pid,
            kill: process.kill.clone(),
            profile: profile.clone(),
            armed: true,
        };
        let said = || browser_said(&stderr.lock().unwrap_or_else(|e| e.into_inner()));
        let exited = async {
            let code = process.wait_exit().await;
            format!(
                "{executable} exited with code {}{}",
                code.map_or("null".to_string(), |c| c.to_string()),
                said()
            )
        };

        let connected = async {
            let endpoint = tokio::select! {
                found = read_endpoint(&profile, Duration::from_secs(20)) => found.map_err(|e| format!("{e}{}", said()))?,
                message = exited => return Err(message),
            };
            let cdp = Cdp::connect(&endpoint).await?;
            let version = cdp
                .send(
                    "Browser.getVersion",
                    json!({}),
                    None,
                    Duration::from_secs(30),
                )
                .await?;
            Ok::<_, String>((cdp, str_at(&version, "product").unwrap_or("").to_string()))
        };
        match connected.await {
            Ok((cdp, version)) => {
                guard.armed = false;
                Ok(Browser {
                    process,
                    cdp,
                    profile,
                    executable: executable.to_string(),
                    version,
                })
            }
            Err(error) => {
                guard.armed = false;
                process.kill.notify_one();
                if let Some(pid) = process.pid {
                    kill_pid(pid);
                }
                remove_profile(&profile).await;
                Err(error)
            }
        }
    }

    pub async fn new_page(&self, width: u32, height: u32) -> Result<Page, String> {
        Page::create(self.cdp.clone(), width, height).await
    }

    /// Ends the GPU process, which the browser starts again. A shader that never finishes keeps it busy,
    /// and every tab's drawing waits behind it; a tab's page stays, its WebGL contexts are lost.
    pub async fn restart_gpu(&self) -> Result<bool, String> {
        let info = self
            .cdp
            .send(
                "SystemInfo.getProcessInfo",
                json!({}),
                None,
                Duration::from_secs(5),
            )
            .await?;
        let mut ended = false;
        for process in info
            .get("processInfo")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if str_at(process, "type") == Some("GPU") {
                if let Some(id) = process.get("id").and_then(Value::as_u64) {
                    ended = kill_pid(id as u32) || ended;
                }
            }
        }
        Ok(ended)
    }

    pub fn is_closed(&self) -> bool {
        self.cdp.is_closed()
    }

    pub async fn close(&self) {
        let _ = self
            .cdp
            .send("Browser.close", json!({}), None, Duration::from_secs(3))
            .await;
        self.cdp.close().await;
        if !self.process.has_exited()
            && tokio::time::timeout(Duration::from_secs(3), self.process.wait_exit())
                .await
                .is_err()
        {
            self.process.kill.notify_one();
        }
        remove_profile(&self.profile).await;
    }

    /// For process exit, when there is no time to wait: the profile is left in the temp dir.
    pub fn kill(&self) {
        self.process.kill.notify_one();
        if let Some(pid) = self.process.pid {
            kill_pid(pid);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_lowercase(), v.to_string()))
            .collect();
        move |name| map.get(&name.to_lowercase()).cloned()
    }

    // Each `WebTools` has a list of its own: counting the browsers of one does not move with the
    // browsers another has at the same time (the list of the whole process did).
    #[test]
    fn each_list_of_live_browsers_is_its_own() {
        let (mine, other) = (LiveBrowsers::new(), LiveBrowsers::new());
        other.add(4_000_000_002, Arc::new(Notify::new()));
        assert!(!mine.is_live(4_000_000_001));
        mine.add(4_000_000_001, Arc::new(Notify::new()));
        assert!(mine.is_live(4_000_000_001) && !mine.is_live(4_000_000_002));
        assert_eq!((mine.count(), other.count()), (1, 1));
        mine.remove(4_000_000_001);
        assert!(
            !mine.is_live(4_000_000_001),
            "gone although another list has a browser"
        );
        assert_eq!((mine.count(), other.count()), (0, 1));
    }

    #[test]
    fn looks_for_chrome_then_edge_then_chromium_in_each_windows_install_root() {
        let env = env_of(&[
            ("ProgramFiles", "C:\\Program Files"),
            ("ProgramFiles(x86)", "C:\\Program Files (x86)"),
            ("LOCALAPPDATA", "C:\\Users\\u\\AppData\\Local"),
        ]);
        let list = browser_candidates("win32", &env);
        assert_eq!(
            list[0],
            "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe"
        );
        let at = |path: &str| {
            list.iter()
                .position(|p| p == path)
                .unwrap_or_else(|| panic!("{path} missing"))
        };
        let local_chrome =
            at("C:\\Users\\u\\AppData\\Local\\Google\\Chrome\\Application\\chrome.exe");
        let edge_x86 = at("C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe");
        assert!(edge_x86 > local_chrome);
        assert_eq!(list.len(), 9);
        assert!(list
            .last()
            .unwrap()
            .ends_with("Chromium\\Application\\chrome.exe"));
    }

    #[test]
    fn looks_in_the_applications_folders_on_macos_and_on_path_on_linux() {
        let mac = browser_candidates("darwin", &env_of(&[("HOME", "/Users/u")]));
        assert!(mac.contains(
            &"/Users/u/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge".to_string()
        ));
        assert_eq!(
            mac[0],
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
        );
        let linux = browser_candidates("linux", &env_of(&[("PATH", "/usr/bin:/snap/bin")]));
        assert!(linux.contains(&"/snap/bin/chromium".to_string()));
        assert_eq!(linux[0], "/usr/bin/google-chrome");
    }

    #[test]
    fn takes_ai_bridge_browser_as_the_only_one() {
        let env = env_of(&[
            ("AI_BRIDGE_BROWSER", " D:\\tools\\chrome.exe "),
            ("ProgramFiles", "C:\\Program Files"),
        ]);
        assert_eq!(browser_candidates("win32", &env), ["D:\\tools\\chrome.exe"]);
        // Blank means not set.
        let blank = env_of(&[
            ("AI_BRIDGE_BROWSER", "  "),
            ("ProgramFiles", "C:\\Program Files"),
        ]);
        assert_eq!(browser_candidates("win32", &blank).len(), 3);
    }

    #[test]
    fn gives_the_browser_the_account_profile_folder_back_on_windows() {
        let env = env_of(&[("USERPROFILE", "C:\\isolated\\home"), ("PATH", "C:\\bin")]);
        assert_eq!(
            browser_env(&env, "win32", &|| Some("C:\\Users\\u".to_string())),
            Some("C:\\Users\\u".to_string())
        );
    }

    #[test]
    fn leaves_the_environment_as_it_is_elsewhere_or_when_there_is_no_account_folder() {
        let env = env_of(&[("USERPROFILE", "C:\\Users\\u"), ("HOME", "/home/u")]);
        assert_eq!(
            browser_env(&env, "win32", &|| Some("C:\\Users\\u".to_string())),
            None
        );
        assert_eq!(
            browser_env(&env, "linux", &|| Some("/other".to_string())),
            None
        );
        assert_eq!(browser_env(&env, "win32", &|| None), None);
    }

    #[test]
    fn quotes_the_plain_messages_before_the_log_lines() {
        let stderr = "[1:2:1017/233954.654:ERROR:a.cc:153] Failed to open cache\r\n\r\nDevTools remote debugging requires a non-default data directory. Specify this using --user-data-dir.\r\n[1:3:1017/233954.684:ERROR:b.cc:147] Missing value\r\n";
        assert_eq!(
            browser_said(stderr),
            "; the browser said: DevTools remote debugging requires a non-default data directory. Specify this using --user-data-dir."
        );
        assert_eq!(
            browser_said("[1:2:x:ERROR:a.cc:1] one\n[1:2:x:ERROR:a.cc:2] two\n"),
            "; the browser said: [1:2:x:ERROR:a.cc:1] one [1:2:x:ERROR:a.cc:2] two"
        );
        assert_eq!(browser_said(""), "");
    }

    #[test]
    fn names_the_likely_cause_of_a_navigation_error() {
        assert_eq!(
            navigation_error("http://localhost:5173", "net::ERR_CONNECTION_REFUSED"),
            "Nothing answers at http://localhost:5173 (net::ERR_CONNECTION_REFUSED). Is the dev server running, and on this port?"
        );
        assert_eq!(
            navigation_error("http://nope.invalid", "net::ERR_NAME_NOT_RESOLVED"),
            "The host of http://nope.invalid was not found (net::ERR_NAME_NOT_RESOLVED)."
        );
        assert_eq!(
            navigation_error("file:///x.html", "net::ERR_FILE_NOT_FOUND"),
            "There is no file at file:///x.html (net::ERR_FILE_NOT_FOUND)."
        );
        assert_eq!(
            navigation_error("http://x", "net::ERR_FAILED"),
            "Could not open http://x: net::ERR_FAILED."
        );
    }

    #[tokio::test]
    async fn removes_the_profiles_of_servers_that_are_gone_and_keeps_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let own = format!("ai-bridge-browser-{}-ghi", std::process::id());
        for name in [
            "ai-bridge-browser-111-abc",
            "ai-bridge-browser-222-def",
            own.as_str(),
            "something-else",
            "ai-bridge-browser-x-abc",
        ] {
            std::fs::create_dir(dir.path().join(name)).unwrap();
        }
        let removed = remove_orphan_profiles(dir.path(), &|pid| pid == 222).await;
        assert_eq!(removed, ["ai-bridge-browser-111-abc"]);
        let mut left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        let mut expected = vec![
            "ai-bridge-browser-222-def".to_string(),
            own,
            "something-else".to_string(),
            "ai-bridge-browser-x-abc".to_string(),
        ];
        expected.sort();
        assert_eq!(left, expected);
    }

    #[test]
    fn reads_the_owner_of_a_profile_from_its_name() {
        assert_eq!(profile_owner("ai-bridge-browser-123-abcdef"), Some(123));
        assert_eq!(profile_owner("ai-bridge-browser--abc"), None);
        assert_eq!(profile_owner("ai-bridge-browser-12"), None);
        assert_eq!(profile_owner("other-12-abc"), None);
    }

    #[test]
    fn this_process_is_alive_and_a_huge_pid_is_not() {
        assert!(is_alive(std::process::id()));
        assert!(!is_alive(4_000_000_000));
    }

    #[test]
    fn a_log_keeps_the_last_300_entries_and_cuts_long_text() {
        let state = PageState::default();
        for i in 0..305 {
            state.record(ConsoleEntry {
                level: "log".into(),
                text: format!("m{i}"),
                where_: None,
            });
        }
        let log = state.log.lock().unwrap();
        assert_eq!(log.len(), 300);
        assert_eq!(log[0].text, "m5");
        drop(log);
        state.record(ConsoleEntry {
            level: "log".into(),
            text: "x".repeat(3000),
            where_: None,
        });
        assert_eq!(state.log.lock().unwrap().last().unwrap().text.len(), 2000);
        assert_eq!(
            where_of(Some("a.js"), Some(2), Some(4)),
            Some("a.js:3:5".to_string())
        );
        assert_eq!(where_of(Some("a.js"), None, None), Some("a.js".to_string()));
        assert_eq!(where_of(Some(""), Some(1), None), None);
        assert_eq!(where_of(None, Some(1), None), None);
    }
}
