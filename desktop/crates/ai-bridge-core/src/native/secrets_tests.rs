//! `request_secret` through the real loop: real shell, temporary home/workspace, loopback gateway.
//!
//! The reference is made at runtime, so the scripted model reads it from the request it receives,
//! exactly as a real model would.
use super::{
    answer, configure, events, request, turn, wait_event, Gateway, PermissionAnswer, Reply,
};
use crate::testing::TestRig;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;

const VALUE: &str = "Hunter2-Very-Secret-Token-0123456789";
const VARIABLE: &str = "API_TOKEN";

/// A gateway whose next reply is computed from the request it answers.
async fn scripted(script: impl Fn(usize, &Value) -> Reply + Send + 'static) -> Gateway {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = format!(
        "http://{}/exact/chat/completions",
        listener.local_addr().unwrap()
    );
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    let task = tokio::spawn(async move {
        let mut index = 0;
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (_, body) = request(&mut socket).await;
            let reply = script(index, &body);
            seen.lock().unwrap().push(body);
            index += 1;
            socket
                .write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", reply.content_type, reply.body.len(), reply.body).as_bytes())
                .await
                .unwrap();
        }
    });
    Gateway {
        endpoint,
        requests,
        task,
    }
}

/// The reference the model was given, read from the request as a model reads it.
fn reference_in(body: &Value) -> String {
    let text = body.to_string();
    let start = text.find("secret:").expect("no reference in the request");
    text[start..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == ':' || *c == '-')
        .collect()
}

fn asks() -> Reply {
    Reply::tools(vec![(
        "ask",
        "request_secret",
        json!({"name":VARIABLE,"reason":"To call the API."}),
    )])
}

/// Prints the value's length, which proves it arrived, and the value, which must be scrubbed.
fn uses(call: &str, reference: &str) -> Reply {
    let command = if cfg!(windows) {
        format!("Write-Output \"len=$($env:{VARIABLE}.Length)\"; Write-Output $env:{VARIABLE}")
    } else {
        format!("printf 'len=%s\\n' \"${{#{VARIABLE}}}\"; printf '%s\\n' \"${VARIABLE}\"")
    };
    Reply::tools(vec![(
        call,
        "run_command",
        json!({"command":command,"secrets":[reference]}),
    )])
}

fn answer_secret(
    rig: &TestRig,
    card: &Value,
    secret: Option<&str>,
    approved: bool,
) -> Result<(), String> {
    rig.services.native.answer_with_fields(
        card["sessionId"].as_str().unwrap(),
        PermissionAnswer {
            always: false,
            run: card["runId"].as_str().unwrap(),
            request: card["event"]["requestId"].as_str().unwrap(),
            call: card["event"]["toolCallId"].as_str().unwrap(),
            approved,
            session: false,
            network: false,
            rule: None,
            reason: None,
            secret: secret.map(str::to_owned),
        },
    )
}

async fn wait_card(rig: &TestRig, call: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(card) = events(rig).into_iter().find(|event| {
                event["event"]["type"] == "permission_requested"
                    && event["event"]["toolCallId"] == json!(call)
            }) {
                return card;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no card for {call}: {:?}", events(rig)))
}

fn tool_result(rig: &TestRig, call: &str) -> Value {
    events(rig)
        .into_iter()
        .find(|event| {
            event["event"]["type"] == "tool_result" && event["event"]["toolCallId"] == json!(call)
        })
        .unwrap_or_else(|| panic!("no result for {call}"))["event"]
        .clone()
}

/// Every file under `dir`, read as bytes, must not hold the value.
fn assert_no_file_holds_the_value(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            assert_no_file_holds_the_value(&path);
        } else if let Ok(bytes) = std::fs::read(&path) {
            assert!(
                !bytes
                    .windows(VALUE.len())
                    .any(|window| window == VALUE.as_bytes()),
                "the value is in {}",
                path.display()
            );
        }
    }
}

#[tokio::test]
async fn a_secret_reaches_one_command_and_nothing_else() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("secret-flow");
    let session = "secret-flow";
    let gateway = scripted(|index, body| match index {
        0 => asks(),
        1 => uses("use", &reference_in(body)),
        // The same reference a second time: it was one use.
        2 => uses("again", &reference_in(body)),
        _ => Reply::final_text("done"),
    })
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "call the API");
    let running = tokio::spawn(async move { native.execute(request, "secret-flow").await });

    let card = wait_card(&rig, "ask").await;
    assert_eq!(card["event"]["name"], json!("request_secret"));
    assert_eq!(card["event"]["preview"]["name"], json!(VARIABLE));
    assert_eq!(
        card["event"]["preview"]["reason"],
        json!("To call the API.")
    );
    // An approval with nothing in it is refused, and the card stays open for the user to correct.
    assert!(answer_secret(&rig, &card, None, true).is_err());
    answer_secret(&rig, &card, Some(VALUE), true).unwrap();

    // The command with a secret raises its own card, names the variable and offers no rule.
    let command_card = wait_card(&rig, "use").await;
    let preview = &command_card["event"]["preview"];
    assert_eq!(preview["secretVariables"], json!([VARIABLE]));
    assert!(preview["rulePrefix"].is_null());
    answer(&rig.services.native, &command_card, true).unwrap();
    running.await.unwrap().unwrap();

    let given = tool_result(&rig, "ask");
    assert_eq!(given["content"]["variable"], json!(VARIABLE));
    assert!(given["content"]["reference"]
        .as_str()
        .is_some_and(|reference| reference.starts_with("secret:")));

    let used = tool_result(&rig, "use");
    let shown = used["content"].to_string();
    assert!(
        shown.contains(&format!("len={}", VALUE.len())),
        "the command did not get the value: {shown}"
    );
    assert!(
        shown.contains(super::super::secrets::REPLACEMENT),
        "{shown}"
    );

    let again = tool_result(&rig, "again");
    assert_eq!(again["isError"], json!(true), "{again}");
    assert_eq!(again["outcome"], json!("not_started"), "{again}");

    // Nowhere: not on the wire to the UI, not in the journal, not to the model, not on disk.
    assert!(!format!("{:?}", rig.sink.sent_to("native-window")).contains(VALUE));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records.len() > 5);
    assert!(!Value::Array(records).to_string().contains(VALUE));
    let bodies = gateway.requests.lock().unwrap().clone();
    assert!(bodies.len() >= 4);
    assert!(!Value::Array(bodies).to_string().contains(VALUE));
    assert_no_file_holds_the_value(&rig.paths.data_dir());
    assert_no_file_holds_the_value(std::path::Path::new(&cwd));
}

#[tokio::test]
async fn a_value_that_reaches_a_journal_by_another_tool_is_hidden_there_too() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("secret-read");
    let session = "secret-read";
    std::fs::write(std::path::Path::new(&cwd).join("token.txt"), VALUE).unwrap();
    let gateway = scripted(|index, _| match index {
        0 => asks(),
        1 => Reply::tools(vec![("read", "read_file", json!({"path":"token.txt"}))]),
        _ => Reply::final_text("done"),
    })
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "go");
    let running = tokio::spawn(async move { native.execute(request, "secret-read").await });
    let card = wait_card(&rig, "ask").await;
    answer_secret(&rig, &card, Some(VALUE), true).unwrap();
    running.await.unwrap().unwrap();

    let read = tool_result(&rig, "read");
    assert!(read["content"]
        .to_string()
        .contains(super::super::secrets::REPLACEMENT));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(!Value::Array(records).to_string().contains(VALUE));
    let bodies = gateway.requests.lock().unwrap().clone();
    assert!(!Value::Array(bodies).to_string().contains(VALUE));
}

#[tokio::test]
async fn cancel_returns_a_plain_declined_error_and_no_reference() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("secret-cancel");
    let session = "secret-cancel";
    let gateway = scripted(|index, _| match index {
        0 => asks(),
        _ => Reply::final_text("understood"),
    })
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "go");
    let running = tokio::spawn(async move { native.execute(request, "secret-cancel").await });
    let card = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
    let result = tool_result(&rig, "ask");
    assert_eq!(result["isError"], json!(true));
    assert_eq!(result["outcome"], json!("not_started"));
    assert!(result["content"]["error"]
        .as_str()
        .is_some_and(|error| error.contains("declined")));
    assert!(!result["content"].to_string().contains("secret:"));
    // Cancel declines the request, it does not stop the turn.
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_declined_command_card_leaves_the_reference_for_the_next_try() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("secret-decline");
    let session = "secret-decline";
    let gateway = scripted(|index, body| match index {
        0 => asks(),
        1 => uses("no", &reference_in(body)),
        2 => uses("yes", &reference_in(body)),
        _ => Reply::final_text("done"),
    })
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "go");
    let running = tokio::spawn(async move { native.execute(request, "secret-decline").await });
    let card = wait_card(&rig, "ask").await;
    answer_secret(&rig, &card, Some(VALUE), true).unwrap();
    let declined = wait_card(&rig, "no").await;
    answer(&rig.services.native, &declined, false).unwrap();
    let approved = wait_card(&rig, "yes").await;
    answer(&rig.services.native, &approved, true).unwrap();
    running.await.unwrap().unwrap();
    assert!(tool_result(&rig, "yes")["content"]
        .to_string()
        .contains(&format!("len={}", VALUE.len())));
}

#[tokio::test]
async fn a_value_is_refused_on_a_card_that_did_not_ask_for_one() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("secret-wrong-card");
    let session = "secret-wrong-card";
    let gateway = scripted(|index, _| match index {
        0 => Reply::tools(vec![(
            "write",
            "write_file",
            json!({"path":"a.txt","content":"x"}),
        )]),
        _ => Reply::final_text("done"),
    })
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "go");
    let running = tokio::spawn(async move { native.execute(request, "secret-wrong").await });
    let card = wait_card(&rig, "write").await;
    assert!(answer_secret(&rig, &card, Some(VALUE), true).is_err());
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
}

#[tokio::test]
async fn a_reference_from_nowhere_never_runs_a_command() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("secret-unknown");
    let session = "secret-unknown";
    let gateway = scripted(|index, _| match index {
        0 => uses("bad", "secret:00000000-0000-0000-0000-000000000000"),
        _ => Reply::final_text("done"),
    })
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "go"), "secret-unknown")
        .await
        .unwrap();
    let result = tool_result(&rig, "bad");
    assert_eq!(result["isError"], json!(true));
    assert_eq!(result["outcome"], json!("not_started"));
    assert!(!events(&rig)
        .iter()
        .any(|event| event["event"]["type"] == "permission_requested"));
}
