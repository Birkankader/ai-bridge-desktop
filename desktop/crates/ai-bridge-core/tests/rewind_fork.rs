//! `REWIND_CODE` and `FORK_SESSION` through the router: the cases of `rewindCode.test.ts` and
//! `forkSession.test.ts`. The CLI of the rewind is `src/bin/fake-claude.rs`, which records how it
//! was started; the fork never starts one.

mod chat_support;

use ai_bridge_core::app_update::{busy_reason, BusyReason};
use ai_bridge_core::sessions::SessionLocations;
use ai_bridge_core::MessageType;
use chat_support::*;
use serde_json::{json, Value};
use std::path::PathBuf;

const SESSION: &str = "7441ab88-2357-4f3c-ac75-79311f5de175";
const SEND: &str = "65653f1e-09ff-4570-a371-ea968d39c2d0";
const CHECKPOINTING: &str = "CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING";

fn rewound() -> Vec<Value> {
    vec![json!({ "emit_raw": format!("Files rewound to state at message {SEND}") })]
}

async fn rewind(rig: &Rig, project: &Project, payload: Value) -> Value {
    let mut full = json!({ "sessionId": SESSION, "sendUuid": SEND, "workingDir": project.path() });
    for (key, value) in payload.as_object().unwrap() {
        if value.is_null() {
            full.as_object_mut().unwrap().remove(key);
        } else {
            full[key] = value.clone();
        }
    }
    let answer = rig.request("w1", MessageType::REWIND_CODE, full).await;
    assert_eq!(
        answer.kind(),
        "ACK",
        "an error of the rewind is an ACK: {:?}",
        answer.payload()
    );
    answer.payload()
}

fn write_claude_settings(rig: &Rig, settings: &str) {
    let dir = rig.home.join(".claude");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.json"), settings).unwrap();
}

// --- REWIND_CODE ------------------------------------------------------------------------------

#[tokio::test]
async fn runs_the_cli_rewind_for_the_given_session_and_send_and_relays_its_line() {
    let rig = Rig::new();
    let project = rig.project("rewind", &rewound());

    let answer = rewind(&rig, &project, json!({})).await;

    // The CLI was run once, with exactly the flag of the exception.
    assert_eq!(project.records().len(), 1);
    assert_eq!(
        project.argv(0),
        ["--resume", SESSION, "--rewind-files", SEND]
    );
    // Its own line, verbatim, trimmed.
    assert_eq!(answer["status"], "ok");
    assert_eq!(
        answer["message"],
        format!("Files rewound to state at message {SEND}")
    );
}

// Without this the CLI answers "File rewinding is not enabled." and exits 1, so the env is part of
// the command, not an optimisation.
#[tokio::test]
async fn carries_file_checkpointing_in_the_env() {
    let rig = Rig::new();
    let project = rig.project("rewind-env", &rewound());

    rewind(&rig, &project, json!({})).await;

    assert_eq!(project.env(0, CHECKPOINTING).as_deref(), Some("true"));
}

// A user who turned Claude's own setting off gets told the feature is off, rather than a rewind
// that reports success while restoring nothing.
#[tokio::test]
async fn omits_the_env_when_the_user_turned_checkpointing_off() {
    let rig = Rig::new();
    write_claude_settings(&rig, r#"{ "fileCheckpointingEnabled": false }"#);
    let project = rig.project("rewind-off", &rewound());

    rewind(&rig, &project, json!({})).await;

    assert_eq!(project.env(0, CHECKPOINTING), None);
}

#[tokio::test]
async fn relays_the_cli_stderr_when_the_rewind_is_refused() {
    let rig = Rig::new();
    let project = rig.project(
        "rewind-refused",
        &[
            json!({ "stderr": "Error: File rewinding is not enabled." }),
            json!({ "exit": 1 }),
        ],
    );

    let answer = rewind(&rig, &project, json!({})).await;

    assert_eq!(answer["status"], "error");
    assert_eq!(answer["error"], "Error: File rewinding is not enabled.");
}

#[tokio::test]
async fn a_cli_that_says_nothing_is_reported_by_its_exit() {
    let rig = Rig::new();
    let project = rig.project("rewind-silent", &[json!({ "exit": 4 })]);

    let answer = rewind(&rig, &project, json!({})).await;

    assert_eq!(answer["status"], "error");
    assert_eq!(answer["error"], "Command failed with exit code 4");
}

#[tokio::test]
async fn refuses_a_request_with_no_session_send_or_directory() {
    let rig = Rig::new();
    let project = rig.project("rewind-missing", &rewound());
    for (key, expected) in [
        ("sessionId", "Missing sessionId"),
        ("sendUuid", "Missing sendUuid"),
    ] {
        let answer = rewind(&rig, &project, json!({ key: null })).await;
        assert_eq!(answer["status"], "error", "{key}");
        assert_eq!(answer["error"], expected, "{key}");
    }
    // No working directory: asked without one, the guard that starts a CLI is not involved.
    let answer = rig
        .request(
            "w1",
            MessageType::REWIND_CODE,
            json!({ "sessionId": SESSION, "sendUuid": SEND }),
        )
        .await
        .payload();
    assert_eq!(answer["status"], "error");
    assert_eq!(answer["error"], "workingDir is required");
    assert!(project.records().is_empty(), "no CLI was started");
}

// Both ids go on a command line, so a value that is not a plain uuid never reaches the CLI.
#[tokio::test]
async fn refuses_a_path_like_id() {
    let rig = Rig::new();
    let project = rig.project("rewind-path", &rewound());
    for (payload, expected) in [
        (
            json!({ "sessionId": "../../etc/passwd" }),
            "Invalid sessionId",
        ),
        (json!({ "sendUuid": "a/b" }), "Invalid sendUuid"),
    ] {
        let answer = rewind(&rig, &project, payload).await;
        assert_eq!(answer["status"], "error");
        assert_eq!(answer["error"], expected);
    }
    assert!(project.records().is_empty());
}

#[tokio::test]
async fn refuses_a_harness_conversation_without_asking_the_cli() {
    let rig = Rig::new();
    let project = rig.project("rewind-harness", &rewound());
    let locations = SessionLocations::new(rig.home.join(".claude"), &rig.paths);
    let dir = locations.harness_sessions_path(&project.path());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{SESSION}.jsonl")),
        json!({ "type": "harness-session", "harness": "opencode", "sessionId": SESSION })
            .to_string()
            + "\n",
    )
    .unwrap();

    let answer = rewind(&rig, &project, json!({})).await;

    assert_eq!(answer["status"], "error");
    assert_eq!(
        answer["error"],
        "Rewinding files is only available for Claude Code conversations"
    );
    assert!(project.records().is_empty());
}

// --- REWIND_CODE and an update of the app ---------------------------------------------------------

// The installer would cut the CLI off while it writes the files back, which leaves the project
// half rewound. So no rewind starts while an update is being installed.
#[tokio::test]
async fn a_rewind_is_refused_while_an_update_is_being_installed_and_runs_nothing() {
    let rig = Rig::new();
    let project = rig.project("rewind-gated", &rewound());
    rig.services.install_gate.raise();

    let answer = rewind(&rig, &project, json!({})).await;

    assert_eq!(answer["status"], "error", "{answer}");
    assert_eq!(answer["error"], "An update is being installed.", "{answer}");
    assert_eq!(answer["reason"], "updateInstalling", "{answer}");
    assert!(
        project.records().is_empty(),
        "claude --rewind-files was not run"
    );
    assert_eq!(busy_reason(&rig.services, false), None);

    // Once the install is given up the same request runs.
    rig.services.install_gate.lower();
    let answer = rewind(&rig, &project, json!({})).await;
    assert_eq!(answer["status"], "ok", "{answer}");
    assert_eq!(project.records().len(), 1);
}

// A rewind that is running is work the install waits for: `busy` with the reason `rewind`, and
// "Install anyway" does not override it.
#[tokio::test]
async fn a_running_rewind_makes_an_app_update_wait_and_install_anyway_does_not_override_it() {
    let rig = Rig::new();
    // The CLI takes a moment to restore the files.
    let project = rig.project(
        "rewind-busy",
        &[json!({ "sleep_ms": 2000 }), rewound().remove(0)],
    );
    rig.host.offer_update("0.14.0");
    let found = rig
        .request("w1", MessageType::CHECK_FOR_UPDATE, json!({}))
        .await
        .payload();
    assert_eq!(found["available"], true, "{found}");
    assert_eq!(busy_reason(&rig.services, true), None);

    let rewinding = rewind(&rig, &project, json!({}));
    let watching = async {
        // The CLI is running, so the rewind is registered (it registers before it starts it).
        rig.wait_for_starts(&project, 1).await;
        for allow in [false, true] {
            assert_eq!(
                busy_reason(&rig.services, allow),
                Some(BusyReason::Rewind),
                "allow = {allow}"
            );
        }
        for payload in [json!({}), json!({ "allowBackgroundTasks": true })] {
            let busy = rig
                .request("w1", MessageType::INSTALL_UPDATE, payload)
                .await
                .payload();
            assert_eq!(busy["status"], "busy", "{busy}");
            assert_eq!(busy["reason"], "rewind", "{busy}");
            assert!(busy.get("count").is_none(), "{busy}");
        }
        assert!(rig.host.update_calls().is_empty(), "nothing was downloaded");
        assert!(!rig.services.install_gate.is_up());
    };
    let (answer, ()) = tokio::join!(rewinding, watching);

    assert_eq!(answer["status"], "ok", "{answer}");
    // It has ended: it no longer holds the install back.
    assert_eq!(busy_reason(&rig.services, true), None);
}

// --- FORK_SESSION -----------------------------------------------------------------------------

fn user(uuid: &str, text: &str) -> Value {
    json!({ "type": "user", "uuid": uuid, "message": { "role": "user", "content": text } })
}

fn assistant_entry(uuid: &str, text: &str) -> Value {
    json!({ "type": "assistant", "uuid": uuid,
        "message": { "role": "assistant", "content": [{ "type": "text", "text": text }] } })
}

/// A project whose Claude sessions directory holds one session, `origin`, written as given.
struct Origin {
    rig: Rig,
    project: Project,
    dir: PathBuf,
}

fn origin(entries: &[String]) -> Origin {
    let rig = Rig::new();
    let project = rig.project("fork", &[]);
    let locations = SessionLocations::new(rig.home.join(".claude"), &rig.paths);
    let dir = locations.claude_sessions_path(&project.path());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("origin.jsonl"), entries.join("\n") + "\n").unwrap();
    Origin { rig, project, dir }
}

fn lines_of(entries: &[Value]) -> Vec<String> {
    entries.iter().map(Value::to_string).collect()
}

impl Origin {
    async fn fork(&self, payload: Value) -> Value {
        let mut full = json!({ "sessionId": "origin", "sendUuid": "u2",
            "workingDir": self.project.path() });
        for (key, value) in payload.as_object().unwrap() {
            if value.is_null() {
                full.as_object_mut().unwrap().remove(key);
            } else {
                full[key] = value.clone();
            }
        }
        let answer = self
            .rig
            .request("w1", MessageType::FORK_SESSION, full)
            .await;
        assert_eq!(answer.kind(), "ACK");
        answer.payload()
    }

    fn branch(&self, session_id: &str) -> Vec<String> {
        std::fs::read_to_string(self.dir.join(format!("{session_id}.jsonl")))
            .unwrap()
            .split('\n')
            .filter(|line| !line.trim().is_empty())
            .map(str::to_owned)
            .collect()
    }

    fn uuids(&self, session_id: &str) -> Vec<String> {
        self.branch(session_id)
            .iter()
            .map(|line| {
                serde_json::from_str::<Value>(line).unwrap()["uuid"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect()
    }

    fn announced(&self) -> Vec<Value> {
        self.rig
            .recorder
            .entries()
            .into_iter()
            .filter(|e| e.kind() == "SESSIONS_UPDATED")
            .map(|e| e.payload())
            .collect()
    }
}

#[tokio::test]
async fn forking_copies_the_conversation_up_to_the_entry_before_the_forked_send() {
    let origin = origin(&lines_of(&[
        user("u1", "first question"),
        assistant_entry("a1", "first answer"),
        user("u2", "second question"),
        assistant_entry("a2", "second answer"),
    ]));

    let answer = origin.fork(json!({})).await;

    assert_eq!(answer["status"], "ok");
    let branch = answer["sessionId"].as_str().unwrap();
    assert_eq!(origin.uuids(branch), ["u1", "a1"]);
}

// The uuids are what `--rewind-files` and `--resume-session-at` name, and the CLI resumes this
// file afterwards - rewriting them would break both.
#[tokio::test]
async fn forking_copies_each_line_byte_for_byte() {
    let original = r#"{ "type" : "user",  "uuid":"u1", "message":{"content":"keep me exactly"} }"#;
    let origin = origin(&[original.to_owned(), user("u2", "fork here").to_string()]);

    let answer = origin.fork(json!({})).await;

    assert_eq!(
        origin.branch(answer["sessionId"].as_str().unwrap()),
        [original]
    );
}

// Attachments trail the message they belong to, and the CLI refuses one as a resume point. So the
// cut lands on the last assistant or user entry, and the trailing entries are dropped with it.
#[tokio::test]
async fn forking_cuts_at_the_last_message_rather_than_at_whatever_precedes_the_send() {
    let origin = origin(&lines_of(&[
        user("u1", "question"),
        assistant_entry("a1", "answer"),
        json!({ "type": "file-history-snapshot", "messageId": "u1", "snapshot": { "messageId": "u1" } }),
        json!({ "type": "mode", "uuid": "m1", "mode": "default" }),
        user("u2", "fork here"),
    ]));

    let answer = origin.fork(json!({})).await;

    assert_eq!(
        origin.uuids(answer["sessionId"].as_str().unwrap()),
        ["u1", "a1"]
    );
}

#[tokio::test]
async fn forking_the_send_that_opens_the_conversation_is_refused() {
    let origin = origin(&lines_of(&[
        user("u2", "the very first thing"),
        assistant_entry("a1", "hi"),
    ]));
    let before = std::fs::read_dir(&origin.dir).unwrap().count();

    let answer = origin.fork(json!({})).await;

    assert_eq!(answer["status"], "error");
    assert_eq!(
        answer["error"],
        "This message opens the conversation, so there is nothing to branch from"
    );
    assert!(origin.announced().is_empty());
    assert_eq!(std::fs::read_dir(&origin.dir).unwrap().count(), before);
}

#[tokio::test]
async fn the_branch_has_a_new_id_and_is_announced_to_every_window() {
    let origin = origin(&lines_of(&[
        user("u1", "a"),
        assistant_entry("a1", "b"),
        user("u2", "c"),
    ]));

    let answer = origin.fork(json!({})).await;

    let branch = answer["sessionId"].as_str().unwrap();
    assert_eq!(branch.len(), 36);
    assert_ne!(branch, "origin");
    // The directory lets windows listing other projects skip the reload.
    assert_eq!(
        origin.announced(),
        [json!({ "action": "upsert",
            "session": { "sessionId": branch, "sessionDir": origin.project.path() } })]
    );
}

#[tokio::test]
async fn forking_leaves_the_original_untouched_and_no_temp_file_behind() {
    let origin = origin(&lines_of(&[
        user("u1", "a"),
        assistant_entry("a1", "b"),
        user("u2", "c"),
    ]));
    let before = std::fs::read_to_string(origin.dir.join("origin.jsonl")).unwrap();

    let answer = origin.fork(json!({})).await;

    assert_eq!(
        std::fs::read_to_string(origin.dir.join("origin.jsonl")).unwrap(),
        before
    );
    let names: Vec<String> = std::fs::read_dir(&origin.dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().all(|name| !name.contains(".tmp")), "{names:?}");
    assert!(names.contains(&format!("{}.jsonl", answer["sessionId"].as_str().unwrap())));
}

#[tokio::test]
async fn forking_a_session_that_is_not_there_is_an_error_not_a_crash() {
    let origin = origin(&lines_of(&[user("u1", "a")]));

    let answer = origin.fork(json!({ "sessionId": "no-such-session" })).await;

    assert_eq!(answer["status"], "error");
    assert!(origin.announced().is_empty());
}

// `sessionId` becomes a path component, so a relative one would read a transcript from outside the
// sessions directory and copy it into the user's session list. The escape points at a file that
// genuinely exists, because one naming something absent fails as "no such file" whether the guard
// is there or not.
#[tokio::test]
async fn forking_refuses_a_session_id_that_climbs_out_of_the_sessions_directory() {
    let origin = origin(&lines_of(&[
        user("u1", "a"),
        assistant_entry("a1", "b"),
        user("u2", "c"),
    ]));
    let outside = origin.rig.dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(
        outside.join("secret.jsonl"),
        lines_of(&[
            user("s1", "not yours"),
            assistant_entry("s2", "nor this"),
            user("s3", "cut"),
        ])
        .join("\n")
            + "\n",
    )
    .unwrap();
    // <rig>/home/.claude/projects/<project> -> <rig>/outside/secret
    let climbing = "../../../../outside/secret".to_owned();
    assert!(
        origin.dir.join(format!("{climbing}.jsonl")).exists(),
        "the escape names a transcript that exists"
    );

    for session_id in [climbing, "sub/dir/origin".to_owned()] {
        let answer = origin
            .fork(json!({ "sessionId": session_id, "sendUuid": "s3" }))
            .await;
        assert_eq!(answer["status"], "error");
        assert_eq!(answer["error"], "Invalid sessionId");
    }
    assert!(origin.announced().is_empty());
    // Nothing was written into the session list either.
    let names: Vec<String> = std::fs::read_dir(&origin.dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["origin.jsonl"]);
}

#[tokio::test]
async fn forking_refuses_an_incomplete_request() {
    let origin = origin(&lines_of(&[user("u1", "a"), user("u2", "b")]));
    for (key, expected) in [
        ("sessionId", "Missing sessionId"),
        ("sendUuid", "Missing sendUuid"),
    ] {
        let answer = origin.fork(json!({ key: null })).await;
        assert_eq!(answer["status"], "error", "{key}");
        assert_eq!(answer["error"], expected, "{key}");
    }
    let answer = origin
        .rig
        .request(
            "w1",
            MessageType::FORK_SESSION,
            json!({ "sessionId": "origin", "sendUuid": "u2" }),
        )
        .await
        .payload();
    assert_eq!(answer["error"], "workingDir is required");
}

#[tokio::test]
async fn a_harness_conversation_is_not_branched() {
    let origin = origin(&lines_of(&[user("u1", "a"), user("u2", "b")]));
    let locations = SessionLocations::new(origin.rig.home.join(".claude"), &origin.rig.paths);
    let dir = locations.harness_sessions_path(&origin.project.path());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("harnessed.jsonl"),
        json!({ "type": "harness-session", "harness": "deepseek", "sessionId": "x" }).to_string()
            + "\n",
    )
    .unwrap();

    let answer = origin.fork(json!({ "sessionId": "harnessed" })).await;

    assert_eq!(answer["status"], "error");
    assert_eq!(
        answer["error"],
        "Branching is only available for Claude Code conversations"
    );
}
