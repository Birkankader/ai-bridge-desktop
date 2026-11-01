use super::*;
use std::sync::atomic::Ordering;

fn fixture() -> (tempfile::TempDir, Arc<Process>) {
    let directory = tempfile::tempdir().unwrap();
    let log = log_file(directory.path(), "p1").unwrap();
    let process = Arc::new(Process::new(
        "p1".into(),
        "chat".into(),
        "npm test --watch".into(),
        directory.path().to_string_lossy().into_owned(),
        "powershell".into(),
        log,
    ));
    (directory, process)
}

fn register(processes: &Processes, id: &str, session: &str, directory: &Path) -> Arc<Process> {
    let log = log_file(directory, id).unwrap();
    let process = Arc::new(Process::new(
        id.into(),
        session.into(),
        format!("watch {id}"),
        directory.to_string_lossy().into_owned(),
        "sh".into(),
        log,
    ));
    processes.register(Arc::clone(&process)).unwrap();
    process
}

#[test]
fn a_chat_runs_at_most_four_processes() {
    let processes = Processes::new();
    let directory = tempfile::tempdir().unwrap();
    for index in 0..MAX_PER_CHAT {
        register(&processes, &format!("p{index}"), "chat", directory.path());
    }
    assert_eq!(processes.running("chat"), MAX_PER_CHAT);
    let refused = processes.register(Arc::new(Process::new(
        "extra".into(),
        "chat".into(),
        "watch extra".into(),
        directory.path().to_string_lossy().into_owned(),
        "sh".into(),
        log_file(directory.path(), "extra").unwrap(),
    )));
    assert!(refused.is_err());
    // Another chat has its own four.
    register(&processes, "other", "second", directory.path());
    assert_eq!(processes.running("second"), 1);
}

#[test]
fn stopped_processes_stay_readable_and_do_not_hold_a_slot() {
    let processes = Processes::new();
    let directory = tempfile::tempdir().unwrap();
    for index in 0..MAX_PER_CHAT {
        register(&processes, &format!("p{index}"), "chat", directory.path());
    }
    processes.stop("chat", "p0").unwrap();
    assert_eq!(processes.running("chat"), MAX_PER_CHAT - 1);
    // Its output remains listable after the stop.
    let listed = processes.list("chat");
    assert!(listed
        .iter()
        .any(|entry| entry["processId"] == "p0" && entry["stopped"] == true));
    // A finished entry is dropped when the next process needs the room.
    register(&processes, "p4", "chat", directory.path());
    let listed = processes.list("chat");
    assert!(!listed.iter().any(|entry| entry["processId"] == "p0"));
    assert!(listed.iter().any(|entry| entry["processId"] == "p4"));
}

#[test]
fn stopping_a_chat_or_the_app_ends_every_process_it_started() {
    let processes = Processes::new();
    let directory = tempfile::tempdir().unwrap();
    for index in 0..2 {
        register(
            &processes,
            &format!("chat-{index}"),
            "chat",
            directory.path(),
        );
    }
    register(&processes, "other", "other-chat", directory.path());
    let stopped = processes.stop_session("chat");
    assert_eq!(stopped.len(), 2);
    assert_eq!(processes.running("chat"), 0);
    assert_eq!(processes.running("other-chat"), 1);
    processes.stop_all();
    assert_eq!(processes.running("other-chat"), 0);
}

#[test]
fn one_chat_cannot_read_or_stop_another_chats_process() {
    let processes = Processes::new();
    let directory = tempfile::tempdir().unwrap();
    register(&processes, "p1", "chat", directory.path());
    assert!(processes.read("other", "p1", 0).is_err());
    assert!(processes.stop("other", "p1").is_err());
    assert_eq!(processes.running("chat"), 1);
}

#[test]
fn output_is_read_by_cursor_and_bounded() {
    let (directory, process) = fixture();
    let processes = Processes::new();
    processes.register(Arc::clone(&process)).unwrap();
    append(&process, b"abcdef").unwrap();
    let first = processes.read("chat", "p1", 0).unwrap();
    assert_eq!(first["data"], "abcdef");
    assert_eq!(first["cursor"], 6);
    assert_eq!(first["hasMore"], false);
    let second = processes.read("chat", "p1", 2).unwrap();
    assert_eq!(second["data"], "cdef");
    assert_eq!(second["cursor"], 6);
    // A cursor past the end is clamped, not an error.
    let beyond = processes.read("chat", "p1", 99).unwrap();
    assert_eq!(beyond["data"], "");
    assert_eq!(beyond["cursor"], 6);
    // Large output comes back in bounded chunks.
    let chunk = vec![b'a'; MAX_READ_BYTES * 2];
    append(&process, &chunk).unwrap();
    let page = processes.read("chat", "p1", 6).unwrap();
    assert_eq!(page["data"].as_str().unwrap().len(), MAX_READ_BYTES);
    assert_eq!(page["hasMore"], true);
    drop(directory);
}

#[test]
fn the_saved_output_stops_at_the_cap_but_the_process_keeps_its_count() {
    let (directory, process) = fixture();
    let block = vec![b'x'; 1024 * 1024];
    for _ in 0..(MAX_LOG_BYTES / (1024 * 1024)) {
        append(&process, &block).unwrap();
    }
    assert_eq!(process.bytes.load(Ordering::SeqCst), MAX_LOG_BYTES);
    // Past the cap nothing more is written, and the caller is told so.
    assert_eq!(append(&process, b"tail").unwrap(), 0);
    let size = std::fs::metadata(&process.log).unwrap().len();
    assert_eq!(size, MAX_LOG_BYTES);
    drop(directory);
}

#[test]
fn a_process_record_carries_its_command_state_and_output_cap() {
    let (_directory, process) = fixture();
    let public = process.public();
    assert_eq!(public["processId"], "p1");
    assert_eq!(public["command"], "npm test --watch");
    assert_eq!(public["running"], true);
    assert_eq!(public["outputCap"], MAX_LOG_BYTES);
    assert_eq!(public["exitCode"], Value::Null);
}
