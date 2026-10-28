//! Windows: Java Swing/AWT controls through the Java Access Bridge.
//!
//! Ports the `Jab` part of `backend/src/agent-tools/computer-use/win-tree.ts`. Swing draws its controls
//! itself, so UI Automation sees one empty window; they are readable only through the Java Access Bridge's
//! client API (`windowsaccessbridge-64.dll`, which ships with Java and is documented by Oracle), when the
//! bridge is on in that Java.
//!
//! The bridge talks to each Java over window messages, so it runs on a thread of its own that keeps
//! pumping them; calls are handed to that thread and waited for.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, RECT};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::{
    CreateEventW, OpenProcess, QueryFullProcessImageNameW, SetEvent, INFINITE, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetWindowRect, MsgWaitForMultipleObjects, PeekMessageW, TranslateMessage,
    MSG, PM_REMOVE, QS_ALLINPUT,
};

/// What the walk of a Java window found, in the shape `win_tree` puts in its JSON.
pub struct JabWalk {
    pub elements: Vec<Value>,
    pub full: bool,
    pub timed_out: bool,
    pub unread: usize,
}

const MAX_STRING_SIZE: usize = 1024;
const SHORT_STRING_SIZE: usize = 256;

/// `AccessibleContextInfo` of AccessBridgePackages.h.
#[repr(C)]
struct Info {
    name: [u16; MAX_STRING_SIZE],
    description: [u16; MAX_STRING_SIZE],
    role: [u16; SHORT_STRING_SIZE],
    role_en_us: [u16; SHORT_STRING_SIZE],
    states: [u16; SHORT_STRING_SIZE],
    states_en_us: [u16; SHORT_STRING_SIZE],
    index_in_parent: i32,
    children_count: i32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    accessible_component: i32,
    accessible_action: i32,
    accessible_selection: i32,
    accessible_text: i32,
    accessible_interfaces: i32,
}

impl Info {
    fn zeroed() -> Info {
        // SAFETY: plain integers and arrays of them: all zeros is a valid value.
        unsafe { std::mem::zeroed() }
    }
}

/// The bridge's functions, resolved from the DLL (cdecl).
#[derive(Clone, Copy)]
struct Api {
    is_java_window: unsafe extern "C" fn(*mut c_void) -> i32,
    context_from_hwnd: unsafe extern "C" fn(*mut c_void, *mut i32, *mut i64) -> i32,
    context_info: unsafe extern "C" fn(i32, i64, *mut Info) -> i32,
    child: unsafe extern "C" fn(i32, i64, i32) -> i64,
    release: unsafe extern "C" fn(i32, i64),
}

type Job = Box<dyn FnOnce(&Api) + Send>;

/// The thread that owns the bridge, reached through a job queue and an event that wakes it.
struct Bridge {
    jobs: Mutex<VecDeque<Job>>,
    wake: isize,
    started: Instant,
}

/// The bridge, loaded once per process: `Err` is why it could not be (kept, as it will not change).
static BRIDGE: Mutex<Option<Result<Arc<Bridge>, String>>> = Mutex::new(None);

fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    text.encode_wide().chain(std::iter::once(0)).collect()
}

fn text_of(units: &[u16]) -> String {
    let len = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..len])
}

/// The bridge's client DLL next to the app's own Java, in JAVA_HOME, or in System32.
fn find_client(pid: u32) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(exe) = process_image(pid) {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.to_path_buf());
        }
    }
    if let Some(home) = std::env::var_os("JAVA_HOME").filter(|h| !h.is_empty()) {
        dirs.push(PathBuf::from(home).join("bin"));
    }
    let root =
        std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
    dirs.push(root.join("System32"));
    dirs.into_iter()
        .map(|dir| dir.join("windowsaccessbridge-64.dll"))
        .find(|path| path.is_file())
}

/// The file a process runs (`MainModule.FileName`).
fn process_image(pid: u32) -> Option<PathBuf> {
    // SAFETY: the handle is closed; the buffer and its length are the call's.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = vec![0u16; 1024];
        let mut length = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        ok.then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..length as usize])))
    }
}

fn resolve<T: Copy>(dll: windows::Win32::Foundation::HMODULE, name: &str) -> Result<T, String> {
    let c_name = format!("{name}\0");
    // SAFETY: a NUL-terminated name; the pointer is reinterpreted as the function type the bridge documents.
    unsafe {
        match GetProcAddress(dll, PCSTR(c_name.as_ptr())) {
            Some(proc) => Ok(std::mem::transmute_copy::<_, T>(&proc)),
            None => Err(format!("{name} is missing from the bridge")),
        }
    }
}

/// Loads the DLL and runs the pump; reports the bridge (or why not) on `ready` once it is up.
fn bridge_thread(path: PathBuf, ready: Sender<Result<Arc<Bridge>, String>>) {
    // SAFETY: loads a DLL the user's own Java ships and calls the functions it documents, on this thread.
    unsafe {
        let units = wide(path.as_os_str());
        let dll = match LoadLibraryW(PCWSTR(units.as_ptr())) {
            Ok(dll) => dll,
            Err(error) => {
                let _ = ready.send(Err(format!(
                    "could not load {} (error {})",
                    path.display(),
                    error.code().0 & 0xffff
                )));
                return;
            }
        };
        let loaded = (|| -> Result<(unsafe extern "C" fn(), Api), String> {
            Ok((
                resolve::<unsafe extern "C" fn()>(dll, "Windows_run")?,
                Api {
                    is_java_window: resolve(dll, "isJavaWindow")?,
                    context_from_hwnd: resolve(dll, "getAccessibleContextFromHWND")?,
                    context_info: resolve(dll, "getAccessibleContextInfo")?,
                    child: resolve(dll, "getAccessibleChildFromContext")?,
                    release: resolve(dll, "releaseJavaObject")?,
                },
            ))
        })();
        let (run, api) = match loaded {
            Ok(loaded) => loaded,
            Err(message) => {
                let _ = ready.send(Err(message));
                return;
            }
        };
        let wake = match CreateEventW(None, false, false, PCWSTR::null()) {
            Ok(wake) => wake,
            Err(error) => {
                let _ = ready.send(Err(error.message()));
                return;
            }
        };
        run();
        let bridge = Arc::new(Bridge {
            jobs: Mutex::new(VecDeque::new()),
            wake: wake.0 as isize,
            started: Instant::now(),
        });
        let _ = ready.send(Ok(bridge.clone()));
        loop {
            MsgWaitForMultipleObjects(Some(&[wake]), false, INFINITE, QS_ALLINPUT);
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            loop {
                let next = bridge
                    .jobs
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .pop_front();
                match next {
                    Some(job) => job(&api),
                    None => break,
                }
            }
        }
    }
}

/// The bridge, started on the first use. The `Err` is the reader's problem word: `no-client` or `load-failed: ...`.
fn start(pid: u32) -> Result<Arc<Bridge>, String> {
    start_in(
        &BRIDGE,
        || find_client(pid),
        |path, ready| {
            std::thread::Builder::new()
                .name("java-access-bridge".to_string())
                .spawn(move || bridge_thread(path, ready))
                .map(|_| ())
        },
        START_WAIT,
    )
}

/// How long the first use waits for the bridge's thread to say it is up.
const START_WAIT: Duration = Duration::from_secs(10);

type Slot = Mutex<Option<Result<Arc<Bridge>, String>>>;

/// [`start`] over a slot, a way to find the client and a way to run the thread: the bridge has one
/// thread for the life of the process, whatever the first use made of it. A thread that was started
/// and did not answer in time may still come up, so the failure is kept in the slot like any other:
/// asking again would start a second thread that loads the same library and pumps the same
/// messages.
fn start_in(
    slot: &Slot,
    find: impl FnOnce() -> Option<PathBuf>,
    run: impl FnOnce(PathBuf, Sender<Result<Arc<Bridge>, String>>) -> std::io::Result<()>,
    wait: Duration,
) -> Result<Arc<Bridge>, String> {
    let mut slot = slot.lock().unwrap_or_else(|e| e.into_inner());
    match &*slot {
        Some(Ok(bridge)) => return Ok(bridge.clone()),
        Some(Err(error)) => return Err(format!("load-failed: {error}")),
        None => {}
    }
    let path = find().ok_or_else(|| "no-client".to_string())?;
    let (ready, started) = channel();
    run(path, ready).map_err(|error| format!("load-failed: {error}"))?;
    match started.recv_timeout(wait) {
        Ok(Ok(bridge)) => {
            *slot = Some(Ok(bridge.clone()));
            Ok(bridge)
        }
        Ok(Err(error)) => {
            *slot = Some(Err(error.clone()));
            Err(format!("load-failed: {error}"))
        }
        Err(_) => {
            let error = format!(
                "the bridge did not start within {} seconds",
                wait.as_secs().max(1)
            );
            *slot = Some(Err(error.clone()));
            Err(format!("load-failed: {error}"))
        }
    }
}

/// Runs `work` on the bridge's thread and waits for its answer.
fn call<T: Send + 'static>(
    bridge: &Bridge,
    work: impl FnOnce(&Api) -> T + Send + 'static,
    timeout: Duration,
) -> Result<T, String> {
    let (answer, wait) = channel();
    bridge
        .jobs
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(Box::new(move |api| {
            let _ = answer.send(work(api));
        }));
    // SAFETY: the event handle lives as long as the bridge thread, which lives as long as the process.
    unsafe {
        let _ = SetEvent(HANDLE(bridge.wake as *mut c_void));
    }
    wait.recv_timeout(timeout)
        .map_err(|_| "the Java Access Bridge did not answer".to_string())
}

fn has_state(states: &str, state: &str) -> bool {
    states.split(',').any(|s| s.trim() == state)
}

fn rounded(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// One element, as the reader's JSON: the properties the bridge names, the box in screen pixels.
fn item(info: &Info, parent: i64, window: &RECT, origin: (i32, i32), scale: f64) -> Value {
    let mut map = Map::new();
    map.insert("parent".to_string(), json!(parent));
    for (key, value) in [
        ("role", text_of(&info.role_en_us)),
        ("name", text_of(&info.name)),
        ("description", text_of(&info.description)),
        ("states", text_of(&info.states_en_us)),
    ] {
        if !value.is_empty() {
            map.insert(
                key.to_string(),
                Value::String(super::win_tree::clip_text(&value)),
            );
        }
    }
    map.insert("childrenCount".to_string(), json!(info.children_count));
    if info.width > 0 || info.height > 0 {
        map.insert(
            "boundingRectangle".to_string(),
            json!([
                rounded(f64::from(window.left) + f64::from(info.x - origin.0) * scale),
                rounded(f64::from(window.top) + f64::from(info.y - origin.1) * scale),
                rounded(f64::from(info.width) * scale),
                rounded(f64::from(info.height) * scale)
            ]),
        );
    }
    Value::Object(map)
}

/// Walks a Java window breadth first, on the bridge's thread. `Err("off")`: the bridge cannot read it.
fn walk(
    api: &Api,
    hwnd: isize,
    window: RECT,
    max: usize,
    budget_ms: u64,
    clock: Instant,
) -> Result<JabWalk, String> {
    let (mut vm, mut root) = (0i32, 0i64);
    // SAFETY: calls into the bridge with out-pointers to locals; every object it hands out is released below.
    unsafe {
        if (api.context_from_hwnd)(hwnd as *mut c_void, &mut vm, &mut root) == 0 {
            return Err("off".to_string());
        }
        let mut held: Vec<i64> = vec![root];
        let result = (|| {
            let mut info = Info::zeroed();
            if (api.context_info)(vm, root, &mut info) == 0 {
                return Err("off".to_string());
            }
            // Java reports its own scaled pixels; map them onto the window's screen pixels.
            let mut scale = if info.width > 0 {
                f64::from(window.right - window.left) / f64::from(info.width)
            } else {
                1.0
            };
            if !(0.5..=4.0).contains(&scale) {
                scale = 1.0;
            }
            let origin = (info.x, info.y);
            let mut list: Vec<Value> = vec![item(&info, -1, &window, origin, scale)];
            // Each entry: the element's context, its index in the list, its number of children.
            let mut queue: VecDeque<(i64, usize, i32)> = VecDeque::new();
            if info.children_count > 0 && has_state(&text_of(&info.states_en_us), "showing") {
                queue.push_back((root, 0, info.children_count));
            }
            let over_budget = || clock.elapsed().as_millis() as u64 > budget_ms;
            let (mut timed_out, mut full) = (false, false);
            while !queue.is_empty() && !timed_out && !full {
                if over_budget() {
                    timed_out = true;
                    break;
                }
                let Some((context, index, children)) = queue.pop_front() else {
                    break;
                };
                for i in 0..children {
                    if list.len() >= max {
                        full = true;
                        break;
                    }
                    if over_budget() {
                        timed_out = true;
                        break;
                    }
                    let child = (api.child)(vm, context, i);
                    if child == 0 {
                        continue;
                    }
                    held.push(child);
                    let mut child_info = Info::zeroed();
                    if (api.context_info)(vm, child, &mut child_info) == 0 {
                        continue;
                    }
                    list.push(item(&child_info, index as i64, &window, origin, scale));
                    // Hidden parts (another tab, a closed menu) are listed but not opened.
                    if child_info.children_count > 0
                        && has_state(&text_of(&child_info.states_en_us), "showing")
                    {
                        queue.push_back((child, list.len() - 1, child_info.children_count));
                    }
                }
            }
            Ok(JabWalk {
                elements: list,
                full,
                timed_out,
                unread: queue.len(),
            })
        })();
        for object in held {
            (api.release)(vm, object);
        }
        result
    }
}

/// Reads a Java window's controls. `Err` is the word `win_tree` puts in `java`: `off`, `no-client`,
/// `load-failed: ...` or `failed: ...`.
pub fn read(
    hwnd: HWND,
    pid: u32,
    max: usize,
    budget_ms: u64,
    clock: &Instant,
) -> Result<JabWalk, String> {
    let bridge = start(pid)?;
    let handle = hwnd.0 as isize;
    let failed = |message: String| format!("failed: {message}");
    let ask = |bridge: &Bridge| {
        call(
            bridge,
            move |api| {
                // SAFETY: a plain query of the bridge.
                unsafe { (api.is_java_window)(handle as *mut c_void) != 0 }
            },
            Duration::from_secs(5),
        )
    };
    // Each Java answers the bridge's hello by message; a bridge just started needs a moment to hear them.
    let mut java = ask(&bridge).map_err(failed)?;
    while !java && bridge.started.elapsed() < Duration::from_millis(1500) {
        std::thread::sleep(Duration::from_millis(100));
        java = ask(&bridge).map_err(failed)?;
    }
    if !java {
        return Err("off".to_string());
    }
    let mut window = RECT::default();
    // SAFETY: an out-pointer to a local.
    let _ = unsafe { GetWindowRect(hwnd, &mut window) };
    let left = Duration::from_millis(
        budget_ms
            .saturating_sub(clock.elapsed().as_millis() as u64)
            .max(1000)
            + 10_000,
    );
    let started = *clock;
    call(
        &bridge,
        move |api| walk(api, handle, window, max, budget_ms, started),
        left,
    )
    .map_err(failed)?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str, size: usize) -> Vec<u16> {
        let mut out: Vec<u16> = text.encode_utf16().collect();
        out.resize(size, 0);
        out
    }

    #[test]
    fn reads_the_text_of_a_fixed_array_up_to_its_nul() {
        assert_eq!(text_of(&units("OK", 8)), "OK");
        assert_eq!(text_of(&[b'a' as u16, b'b' as u16]), "ab");
        assert_eq!(text_of(&[0; 4]), "");
    }

    #[test]
    fn checks_a_state_in_the_comma_separated_list() {
        assert!(has_state("enabled,showing, focused", "focused"));
        assert!(has_state("showing", "showing"));
        assert!(!has_state("enabled", "showing"));
        assert!(!has_state("", "showing"));
        assert!(!has_state("showing_x", "showing"));
    }

    #[test]
    fn builds_an_element_with_its_box_mapped_onto_the_window() {
        let mut info = Info::zeroed();
        info.role_en_us[..11].copy_from_slice(&units("push button", 11));
        info.name[..2].copy_from_slice(&units("OK", 2));
        info.states_en_us[..12].copy_from_slice(&units("enabled,show", 12));
        info.children_count = 2;
        info.x = 120;
        info.y = 60;
        info.width = 80;
        info.height = 30;
        // The window starts at (100, 50) on the screen and Java reports it at (100, 50) in its own pixels,
        // at one and a half times the size.
        let window = RECT {
            left: 1000,
            top: 500,
            right: 1600,
            bottom: 800,
        };
        let value = item(&info, 3, &window, (100, 50), 1.5);
        assert_eq!(value["parent"], 3);
        assert_eq!(value["role"], "push button");
        assert_eq!(value["name"], "OK");
        assert_eq!(value["childrenCount"], 2);
        assert_eq!(
            value["boundingRectangle"],
            json!([1030.0, 515.0, 120.0, 45.0])
        );
        assert!(value.get("description").is_none());
        // A zero-size element has no box.
        let none = item(&Info::zeroed(), -1, &window, (0, 0), 1.0);
        assert!(none.get("boundingRectangle").is_none());
    }

    // A bridge thread that was started and did not answer in time may still come up. Asking again
    // started a second thread, loading the same library and pumping the same messages.
    #[test]
    fn a_bridge_that_did_not_answer_in_time_is_not_started_a_second_time() {
        let slot: Slot = Mutex::new(None);
        let starts = std::cell::Cell::new(0);
        let found = || Some(PathBuf::from("accessbridge.dll"));
        let silent = |_: PathBuf, ready: Sender<Result<Arc<Bridge>, String>>| {
            starts.set(starts.get() + 1);
            // The thread is "running": it holds its end open and says nothing.
            std::mem::forget(ready);
            Ok(())
        };
        let first = start_in(&slot, found, silent, Duration::from_millis(50)).err();
        assert!(first
            .unwrap()
            .starts_with("load-failed: the bridge did not start"));
        let second = start_in(&slot, found, silent, Duration::from_millis(50)).err();
        assert!(second
            .unwrap()
            .starts_with("load-failed: the bridge did not start"));
        assert_eq!(starts.get(), 1, "a second thread was started");
    }

    #[test]
    fn a_bridge_that_failed_to_load_is_reported_the_same_way_every_time() {
        let slot: Slot = Mutex::new(None);
        let starts = std::cell::Cell::new(0);
        let fails = |_: PathBuf, ready: Sender<Result<Arc<Bridge>, String>>| {
            starts.set(starts.get() + 1);
            let _ = ready.send(Err("could not load accessbridge.dll (error 126)".to_owned()));
            Ok(())
        };
        let found = || Some(PathBuf::from("accessbridge.dll"));
        for _ in 0..2 {
            let error = start_in(&slot, found, fails, Duration::from_secs(5))
                .err()
                .unwrap();
            assert_eq!(
                error,
                "load-failed: could not load accessbridge.dll (error 126)"
            );
        }
        assert_eq!(starts.get(), 1);
    }

    #[test]
    fn no_client_library_means_no_thread_at_all() {
        let slot: Slot = Mutex::new(None);
        let never = |_: PathBuf, _: Sender<Result<Arc<Bridge>, String>>| -> std::io::Result<()> {
            panic!("a thread was started without a library to load")
        };
        let error = start_in(&slot, || None, never, Duration::from_millis(10))
            .err()
            .unwrap();
        assert_eq!(error, "no-client");
        // And it is looked for again next time: a Java may have been started since.
        assert!(slot.lock().unwrap().is_none());
    }

    #[test]
    fn the_context_info_struct_has_the_size_the_bridge_uses() {
        // 2 x 1024 + 4 x 256 wide characters, then 11 ints.
        assert_eq!(
            std::mem::size_of::<Info>(),
            (2 * 1024 + 4 * 256) * 2 + 11 * 4
        );
    }

    #[test]
    fn without_a_java_the_client_dll_is_not_found_next_to_this_process() {
        // This test process is not a Java; the DLL is found only if JAVA_HOME or System32 has it.
        let found = find_client(std::process::id());
        if let Some(path) = found {
            assert!(path.ends_with("windowsaccessbridge-64.dll"));
        }
    }
}
