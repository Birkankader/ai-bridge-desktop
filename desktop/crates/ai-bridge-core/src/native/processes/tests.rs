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
fn escape_codes_go_and_text_stays_even_when_a_sequence_is_cut_in_two() {
    let clean = clean_output(
        "\u{1b}[1;31mred\u{1b}[0m \u{1b}]8;;https://x\u{1b}\\link\u{1b}]8;;\u{7} ok\tdone\n",
    );
    assert_eq!(clean, "red link ok\tdone\n");
    // A title sequence, a charset switch and a bare control character.
    assert_eq!(clean_output("\u{1b}]0;title\u{7}a\u{1b}(Bb\u{8}c"), "abc");

    // Two reads that split the sequence still remove all of it.
    let mut stripper = AnsiStripper::default();
    assert_eq!(stripper.push("before\u{1b}[3"), "before");
    assert_eq!(stripper.push("8;5;1mafter"), "after");

    // A sequence that never ends gives up at the end of its line, so it cannot eat the output.
    assert_eq!(
        clean_output("\u{1b}]unterminated\nnext line"),
        "\nnext line"
    );
    assert_eq!(clean_output("\u{1b}[12\nnext"), "\nnext");
}

#[test]
fn a_line_a_progress_bar_rewrote_keeps_what_the_terminal_shows() {
    assert_eq!(
        clean_output("start\n  1%\r 50%\r100%\r\ndone\r\n"),
        "start\n100%\ndone\n"
    );
}

#[test]
fn a_chunk_never_ends_inside_a_character() {
    assert_eq!(complete_utf8_len(b"abc"), 3);
    assert_eq!(complete_utf8_len("é".as_bytes()), 2);
    assert_eq!(complete_utf8_len(&"é".as_bytes()[..1]), 0);
    assert_eq!(complete_utf8_len(&"€".as_bytes()[..2]), 0);
    assert_eq!(complete_utf8_len(b"ok\xE2\x82"), 2);
    // Bytes that are not UTF-8 at all are not held back.
    assert_eq!(complete_utf8_len(b"\xFF\xFE"), 2);

    let (directory, process) = fixture();
    let processes = Processes::new();
    processes.register(Arc::clone(&process)).unwrap();
    // A character across the read limit waits for the next read, and the cursor says so.
    let mut bytes = vec![b'a'; MAX_READ_BYTES - 1];
    bytes.extend_from_slice("é!".as_bytes());
    append(&process, &bytes).unwrap();
    let first = processes.read("chat", "p1", 0).unwrap();
    assert_eq!(first["cursor"], MAX_READ_BYTES - 1);
    assert_eq!(first["hasMore"], true);
    let second = processes
        .read("chat", "p1", MAX_READ_BYTES as u64 - 1)
        .unwrap();
    assert_eq!(second["data"], "é!");
    drop(directory);
}

#[test]
fn the_model_reads_clean_output_and_the_saved_file_keeps_the_bytes() {
    let (_directory, process) = fixture();
    let processes = Processes::new();
    processes.register(Arc::clone(&process)).unwrap();
    append(&process, b"\x1b[32mpassed\x1b[0m\n").unwrap();
    let read = processes.read("chat", "p1", 0).unwrap();
    assert_eq!(read["data"], "passed\n");
    assert_eq!(read["cursor"], 16);
    assert_eq!(
        std::fs::read(&process.log).unwrap(),
        b"\x1b[32mpassed\x1b[0m\n"
    );
}

#[test]
fn saved_output_stays_readable_after_the_process_is_gone_and_only_by_its_whole_id() {
    let processes = Processes::new();
    let directory = tempfile::tempdir().unwrap();
    let id = "0b4a7d0e-6f0a-4f5e-9a39-1a2b3c4d5e6f";
    std::fs::write(log_file(directory.path(), id).unwrap(), b"kept").unwrap();
    let read = processes
        .read_or_saved("chat", Some(directory.path()), id, 0)
        .unwrap();
    assert_eq!(read["data"], "kept");
    assert_eq!(read["running"], false);
    assert_eq!(read["hasMore"], false);

    // A live process is read as before, and is its own chat's only.
    let live = register(&processes, "live", "chat", directory.path());
    append(&live, b"now").unwrap();
    let read = processes.read_or_saved("chat", None, "live", 0).unwrap();
    assert_eq!(read["data"], "now");
    assert_eq!(read["running"], true);
    assert!(processes
        .read_or_saved("other", Some(directory.path()), "live", 0)
        .is_err());

    // Nothing but a whole id names a file: no traversal, no other spelling, no missing log.
    std::fs::write(directory.path().join("secret.log"), b"secret").unwrap();
    for bad in [
        "../secret",
        "..\\secret",
        "secret",
        "",
        "urn:uuid:0b4a7d0e-6f0a-4f5e-9a39-1a2b3c4d5e6f",
        "0b4a7d0e6f0a4f5e9a391a2b3c4d5e6f",
        "11111111-1111-4111-8111-111111111111",
    ] {
        assert!(
            processes
                .read_or_saved("chat", Some(directory.path()), bad, 0)
                .is_err(),
            "{bad}"
        );
    }
    assert!(processes.read_or_saved("chat", None, id, 0).is_err());
}

fn record(seq: u64, event: Value) -> Value {
    json!({"seq": seq, "event": event})
}

fn ended(seq: u64, id: &str) -> Value {
    record(
        seq,
        json!({"type":"process_ended","processId":id,"command":format!("watch {id}"),"exitCode":3,"stopped":false,"bytes":10}),
    )
}

fn request(seq: u64, through: Option<u64>) -> Value {
    let mut event = json!({"type":"provider_request","requestId":"r","purpose":"chat"});
    if let Some(through) = through {
        event["viewThroughSeq"] = json!(through);
    }
    record(seq, event)
}

fn answer(seq: u64) -> Value {
    record(
        seq,
        json!({"type":"provider_message","message":{"role":"assistant"}}),
    )
}

fn delivered(records: &[Value]) -> (String, u64) {
    let mut messages = vec![json!({"role":"user","content":"go on"})];
    let through = deliver_ended(records, &mut messages);
    (messages[0]["content"].as_str().unwrap().to_owned(), through)
}

#[test]
fn an_ended_process_reaches_the_next_request_once() {
    let mut records = vec![request(1, Some(0)), answer(2), ended(3, "p1")];
    let (text, through) = delivered(&records);
    assert!(text.starts_with("go on\n\n[AI Bridge notice"), "{text}");
    assert!(text.contains("p1 `watch p1` exited with code 3."), "{text}");
    assert!(text.contains("read_process_output"), "{text}");
    assert_eq!(through, 3);

    // Once a request that carried it was answered, nothing is said again.
    records.push(request(4, Some(through)));
    records.push(answer(5));
    let (text, through) = delivered(&records);
    assert_eq!(text, "go on");
    assert_eq!(through, 5);
}

#[test]
fn a_request_that_got_no_answer_told_nobody() {
    let records = vec![
        request(1, Some(0)),
        answer(2),
        ended(3, "p1"),
        request(4, Some(3)),
        record(5, json!({"type":"error","message":"stream broke"})),
    ];
    assert!(delivered(&records).0.contains("p1"));
}

/// A process that ends during a provider outage: the retry sends the messages built before it ended,
/// so that answer did not tell the model and the next request still must.
#[test]
fn a_process_that_ends_after_the_messages_were_built_waits_for_the_next_request() {
    let records = vec![
        request(1, Some(0)),
        ended(2, "during-the-wait"),
        request(3, Some(0)),
        answer(4),
    ];
    assert!(delivered(&records).0.contains("during-the-wait"));
    // The same order in a journal without the field counts from the request itself.
    let records = vec![
        request(1, None),
        ended(2, "before"),
        request(3, None),
        answer(4),
    ];
    assert_eq!(delivered(&records).0, "go on");
}

#[test]
fn a_summary_or_sampling_request_does_not_count_as_telling_the_model() {
    let records = vec![
        ended(1, "p1"),
        record(2, json!({"type":"provider_request","purpose":"compaction"})),
        answer(3),
    ];
    assert!(delivered(&records).0.contains("p1"));
}

#[test]
fn the_note_says_how_each_process_ended_and_stays_small() {
    let mut app_restart = ended(1, "gone");
    app_restart["event"]["reason"] = json!("app_restart");
    app_restart["event"]["exitCode"] = Value::Null;
    let mut stopped = ended(2, "halted");
    stopped["event"]["stopped"] = json!(true);
    let (text, _) = delivered(&[app_restart, stopped]);
    assert!(text.contains("ended when the app closed"), "{text}");
    assert!(
        text.contains("halted `watch halted` was stopped."),
        "{text}"
    );

    let mut many: Vec<Value> = (0..30)
        .map(|seq| ended(seq + 1, &format!("p{seq}")))
        .collect();
    many[29]["event"]["command"] = json!("x".repeat(5000));
    let (text, _) = delivered(&many);
    assert!(text.contains("22 earlier ones are left out"), "{text}");
    assert!(!text.contains("p21 "), "{text}");
    assert!(text.contains("p29"), "{text}");
    assert!(text.len() < 2048, "{}", text.len());
}

#[test]
fn the_note_goes_on_whatever_the_last_message_is_and_nothing_is_rewritten_before_it() {
    let records = vec![ended(1, "p1")];
    let mut tool_turn = vec![
        json!({"role":"system","content":"base"}),
        json!({"role":"tool","tool_call_id":"c","content":"{\"ok\":true}"}),
    ];
    deliver_ended(&records, &mut tool_turn);
    assert_eq!(tool_turn[0]["content"], "base");
    assert!(tool_turn[1]["content"]
        .as_str()
        .unwrap()
        .starts_with("{\"ok\":true}\n\n[AI Bridge"));
    assert_eq!(tool_turn[1]["tool_call_id"], "c");

    let mut blocks = vec![json!({"role":"user","content":[{"type":"text","text":"look"}]})];
    deliver_ended(&records, &mut blocks);
    assert_eq!(blocks[0]["content"][0]["text"], "look");
    assert_eq!(blocks[0]["content"][1]["type"], "text");
    assert!(blocks[0]["content"][1]["text"]
        .as_str()
        .unwrap()
        .contains("p1"));

    // No message at all: nothing to attach to, and nothing breaks.
    let mut none: Vec<Value> = Vec::new();
    assert_eq!(deliver_ended(&records, &mut none), 1);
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
