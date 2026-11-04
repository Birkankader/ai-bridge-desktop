use super::*;
use crate::native::store::Store;
use crate::Paths;
use serde_json::{json, Value};

struct Fixture {
    _home: tempfile::TempDir,
    _project: tempfile::TempDir,
    store: Store,
    cwd: String,
}
fn fixture() -> Fixture {
    let home = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let store = Store::new(&Paths::new(home.path()));
    let cwd = project.path().to_str().unwrap().to_owned();
    Fixture {
        _home: home,
        _project: project,
        store,
        cwd,
    }
}
impl Fixture {
    fn dir(&self, id: &str) -> PathBuf {
        self.store.directory(&self.cwd, id).unwrap()
    }
    fn append(&self, id: &str, run: &str, event: Value, provider: Option<Value>) {
        let mut journal = self.store.open(&self.cwd, id).unwrap();
        journal.append(run, event, provider).unwrap();
    }
    fn read(&self, id: &str) -> Vec<Value> {
        self.store.read(&self.cwd, id).unwrap()
    }
}
fn two_turns(f: &Fixture, id: &str) {
    f.append(
        id,
        "run-1",
        json!({"type":"turn_started","messageId":"send-1","content":"first"}),
        None,
    );
    f.append(
        id,
        "run-1",
        json!({"type":"assistant_message","messageId":"a-1","text":"first answer"}),
        Some(json!({"raw":{"kept":[1,2,3]}})),
    );
    f.append(
        id,
        "run-1",
        json!({"type":"turn_ended","status":"completed"}),
        None,
    );
    f.append(
        id,
        "run-2",
        json!({"type":"turn_started","messageId":"send-2","content":"second"}),
        None,
    );
}
fn group(seq: u64, session: &str, run: &str) -> Value {
    let usage = json!({"requests":0,"knownPromptTokens":0,"knownCompletionTokens":0,"unknownPromptRequests":0,"unknownCompletionRequests":0});
    json!({"schemaVersion":1,"rootSessionId":session,"rootRunId":run,"revision":seq,"status":"completed","tasks":[],"deadlineAt":"2026-10-29T00:00:00Z","limits":{"maxChildren":4,"maxConcurrentChildren":2,"maxChildRequests":32,"maxChildToolCalls":128,"maxChildContextJsonBytes":33554432},"consumed":{"children":0,"childRequests":0,"childToolCalls":0,"childContextJsonBytes":0},"parentUsage":usage,"childUsage":usage,"totalUsage":usage})
}

#[test]
fn branch_keeps_the_exact_prefix_and_leaves_the_source_untouched() {
    let f = fixture();
    two_turns(&f, "source");
    std::fs::write(f.dir("source").join("title.txt"), "Source title").unwrap();
    let source_raw = std::fs::read(f.dir("source").join("journal.jsonl")).unwrap();
    let source_records = f.read("source");
    let branch = create(&f.store, &f.cwd, "source", "send-2").unwrap();
    assert_ne!(branch, "source");
    let records = f.read(&branch);
    assert_eq!(records.len(), 3);
    assert!(records.iter().all(|r| r["sessionId"] == json!(branch)));
    assert_eq!(records[0]["event"]["messageId"], "send-1");
    assert_eq!(records[1]["provider"]["raw"]["kept"], json!([1, 2, 3]));
    assert_eq!(records[1]["event"]["text"], "first answer");
    assert_eq!(records[2]["event"]["type"], "turn_ended");
    assert_eq!(records[0]["seq"], 1);
    assert_eq!(records[0]["runId"], "run-1");
    assert!(records[0]["timestamp"].is_string());
    assert_eq!(f.read("source"), source_records);
    assert_eq!(
        std::fs::read(f.dir("source").join("journal.jsonl")).unwrap(),
        source_raw
    );
    assert_eq!(
        std::fs::read_to_string(f.dir(&branch).join("title.txt")).unwrap(),
        "Source title"
    );
    let metadata: Value =
        serde_json::from_slice(&std::fs::read(f.dir(&branch).join("metadata.json")).unwrap())
            .unwrap();
    assert_eq!(metadata["sessionId"], json!(branch));
    assert_eq!(metadata["fork"]["sourceSessionId"], "source");
    assert_eq!(metadata["fork"]["sourceCutSeq"], 3);
    assert_eq!(metadata["fork"]["sourceRecordCount"], 3);
    let lines: Vec<&str> = std::str::from_utf8(&source_raw)
        .unwrap()
        .split('\n')
        .filter(|line| !line.trim().is_empty())
        .collect();
    let expected = digest(format!("{}\n", lines[..3].join("\n")).as_bytes());
    assert_eq!(metadata["fork"]["sourcePrefixSha256"], json!(expected));

    // Both journals are open for appending: the source after its cut, the branch after its copy.
    f.append(
        "source",
        "run-2",
        json!({"type":"assistant_message","messageId":"a-2","text":"two"}),
        None,
    );
    f.append(
        &branch,
        "run-3",
        json!({"type":"turn_started","messageId":"send-3","content":"third"}),
        None,
    );
    assert_eq!(f.read("source").len(), 5);
    assert_eq!(f.read(&branch).len(), 4);
    assert_eq!(f.store.list(&f.cwd).unwrap().len(), 2);
}

/// D8: one line the store could not read and left out of the conversation refused every branch of it
/// as "changed while it was being branched".
#[test]
fn a_line_that_cannot_be_read_does_not_refuse_the_branch() {
    let f = fixture();
    two_turns(&f, "source");
    let path = f.dir("source").join("journal.jsonl");
    let raw = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
    let mut lines = raw.lines().map(str::to_owned).collect::<Vec<_>>();
    lines.insert(2, "{\"schemaVersion\":1,\"bro".into());
    std::fs::write(&path, format!("{}\n", lines.join("\n"))).unwrap();
    assert_eq!(f.read("source").len(), 4);
    let branch = create(&f.store, &f.cwd, "source", "send-2").unwrap();
    let records = f.read(&branch);
    assert_eq!(records.len(), 3);
    assert_eq!(records[2]["event"]["type"], "turn_ended");
}

#[test]
fn first_send_unknown_session_and_unknown_message_create_no_branch() {
    let f = fixture();
    two_turns(&f, "source");
    assert!(create(&f.store, &f.cwd, "source", "send-1")
        .unwrap_err()
        .contains("opens the conversation"));
    assert!(create(&f.store, &f.cwd, "source", "missing").is_err());
    assert!(create(&f.store, &f.cwd, "missing", "send-2").is_err());
    assert!(create(&f.store, &f.cwd, "source", "").is_err());
    assert_eq!(f.store.list(&f.cwd).unwrap().len(), 1);
    assert!(!f
        .store
        .directory(&f.cwd, "source")
        .unwrap()
        .parent()
        .unwrap()
        .read_dir()
        .unwrap()
        .any(|entry| entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with('.')));
}

#[test]
fn saved_outputs_are_relocated_with_exact_bytes_and_provider_data_stays_original() {
    let f = fixture();
    let output = f.dir("source").join("output");
    std::fs::create_dir_all(&output).unwrap();
    let saved = output.join("tool-1.txt");
    std::fs::write(&saved, b"0123456789abcdef").unwrap();
    let path = saved.to_str().unwrap().to_owned();
    f.append(
        "source",
        "run-1",
        json!({"type":"turn_started","messageId":"send-1","content":"first"}),
        None,
    );
    f.append("source","run-1",json!({"type":"tool_result","toolCallId":"call-1","name":"read_file","outcome":"success","content":{"content":"page","outputPath":path,"nextOffset":10}}),None);
    f.append(
        "source",
        "run-1",
        json!({"type":"assistant_message","messageId":"a-1","text":"read"}),
        Some(json!({"raw":{"mentioned":path}})),
    );
    f.append(
        "source",
        "run-1",
        json!({"type":"turn_ended","status":"completed"}),
        None,
    );
    f.append(
        "source",
        "run-2",
        json!({"type":"turn_started","messageId":"send-2","content":"second"}),
        None,
    );
    let branch = create(&f.store, &f.cwd, "source", "send-2").unwrap();
    let records = f.read(&branch);
    let relocated = records[1]["event"]["content"]["outputPath"]
        .as_str()
        .unwrap();
    assert!(relocated.starts_with(f.dir(&branch).join("output").to_str().unwrap()));
    assert_ne!(relocated, path);
    assert_eq!(
        std::fs::read(relocated).unwrap(),
        b"0123456789abcdef".to_vec()
    );
    assert_eq!(records[2]["provider"]["raw"]["mentioned"], json!(path));
    // The branch no longer needs the source session: deleting it keeps paging readable.
    f.store.delete(&f.cwd, "source").unwrap();
    assert_eq!(
        std::fs::read(
            records[1]["event"]["content"]["outputPath"]
                .as_str()
                .unwrap()
        )
        .unwrap(),
        b"0123456789abcdef".to_vec()
    );
}

#[test]
fn missing_or_escaping_saved_outputs_fail_without_creating_a_branch() {
    let f = fixture();
    let output = f.dir("source").join("output");
    std::fs::create_dir_all(&output).unwrap();
    let missing = output.join("missing.txt").to_str().unwrap().to_owned();
    f.append(
        "source",
        "run-1",
        json!({"type":"turn_started","messageId":"send-1","content":"first"}),
        None,
    );
    f.append("source","run-1",json!({"type":"tool_result","toolCallId":"call-1","name":"read_file","outcome":"success","content":{"outputPath":missing}}),None);
    f.append(
        "source",
        "run-1",
        json!({"type":"turn_ended","status":"completed"}),
        None,
    );
    f.append(
        "source",
        "run-2",
        json!({"type":"turn_started","messageId":"send-2","content":"second"}),
        None,
    );
    assert!(create(&f.store, &f.cwd, "source", "send-2")
        .unwrap_err()
        .contains("missing"));
    assert_eq!(f.store.list(&f.cwd).unwrap().len(), 1);

    let f = fixture();
    let output = f.dir("source").join("output");
    std::fs::create_dir_all(&output).unwrap();
    let escaping = output.join("..").join("escape.txt");
    std::fs::write(&escaping, b"secret").unwrap();
    f.append(
        "source",
        "run-1",
        json!({"type":"turn_started","messageId":"send-1","content":"first"}),
        None,
    );
    f.append("source","run-1",json!({"type":"tool_result","toolCallId":"call-1","name":"read_file","outcome":"success","content":{"outputPath":escaping.to_str().unwrap()}}),None);
    f.append(
        "source",
        "run-1",
        json!({"type":"turn_ended","status":"completed"}),
        None,
    );
    f.append(
        "source",
        "run-2",
        json!({"type":"turn_started","messageId":"send-2","content":"second"}),
        None,
    );
    assert!(create(&f.store, &f.cwd, "source", "send-2").is_err());
    assert_eq!(f.store.list(&f.cwd).unwrap().len(), 1);
}

#[test]
fn delegated_task_records_are_not_copied_into_a_branch() {
    let f = fixture();
    f.append(
        "source",
        "run-1",
        json!({"type":"turn_started","messageId":"send-1","content":"first"}),
        None,
    );
    f.append(
        "source",
        "run-1",
        json!({"type":"delegation_started","group":group(2, "source", "run-1")}),
        None,
    );
    f.append(
        "source",
        "comp-1",
        json!({"type":"compaction_started","compactionId":"comp-1","sourceHeadSeq":2,"coveredThroughSeq":2,"beforeContextJsonBytes":1000}),
        None,
    );
    f.append(
        "source",
        "run-1",
        json!({"type":"turn_ended","status":"completed"}),
        None,
    );
    f.append(
        "source",
        "run-2",
        json!({"type":"turn_started","messageId":"send-2","content":"second"}),
        None,
    );
    let branch = create(&f.store, &f.cwd, "source", "send-2").unwrap();
    let records = f.read(&branch);
    assert_eq!(records.len(), 2);
    assert!(records.iter().all(|r| {
        !r["event"]["type"]
            .as_str()
            .is_some_and(|t| t.starts_with("delegation_") || t.starts_with("compaction_"))
    }));
    assert_eq!(f.read("source").len(), 5);
}

#[test]
fn a_compaction_record_without_delegation_is_copied_and_its_source_paths_stay_exact() {
    let f = fixture();
    let output = f.dir("source").join("output");
    std::fs::create_dir_all(&output).unwrap();
    let saved = output.join("tool-1.txt");
    std::fs::write(&saved, b"page").unwrap();
    let path = saved.to_str().unwrap().to_owned();
    f.append(
        "source",
        "run-1",
        json!({"type":"turn_started","messageId":"send-1","content":"first"}),
        None,
    );
    f.append("source","run-1",json!({"type":"tool_result","toolCallId":"call-1","name":"read_file","outcome":"success","content":{"outputPath":path}}),None);
    f.append(
        "source",
        "run-1",
        json!({"type":"turn_ended","status":"completed"}),
        None,
    );
    f.append(
        "source",
        "comp-1",
        json!({"type":"compaction_started","compactionId":"comp-1","sourceHeadSeq":3,"coveredThroughSeq":3,"beforeContextJsonBytes":1000}),
        None,
    );
    f.append(
        "source",
        "run-2",
        json!({"type":"turn_started","messageId":"send-2","content":"second"}),
        None,
    );
    let branch = create(&f.store, &f.cwd, "source", "send-2").unwrap();
    let records = f.read(&branch);
    assert_eq!(records.len(), 4);
    assert_eq!(records[3]["event"]["type"], "compaction_started");
    assert_eq!(records[3]["event"]["compactionId"], "comp-1");
    // Rewriting this would invalidate the summary hash, so the recorded path stays exact.
    assert_eq!(records[1]["event"]["content"]["outputPath"], json!(path));
    assert!(!f.dir(&branch).join("output").exists());
}
