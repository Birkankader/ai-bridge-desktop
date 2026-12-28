//! The traffic of GLM-5.3-Flash, replayed as bytes through the real runtime. The fixtures are written
//! from the provider's documentation and not recorded (`tests/data/native_replay/README.md`). What these
//! tests add to the hand-built frames elsewhere is the raw bytes and where they break: a frame, a
//! multi-byte character or a line end may arrive in two pieces, with time between them.
use super::*;
use std::path::Path;

/// How one body is cut into HTTP chunks.
#[derive(Clone, Copy, Debug)]
enum Split {
    Whole,
    Fixed(usize),
    EveryByte,
    /// Serves the file with CRLF line ends, cut right after each CR.
    BetweenCrAndLf,
}
const SPLITS: [Split; 4] = [
    Split::Whole,
    Split::Fixed(7),
    Split::EveryByte,
    Split::BetweenCrAndLf,
];

fn pieces(body: &[u8], split: Split) -> Vec<&[u8]> {
    match split {
        Split::Whole => vec![body],
        Split::Fixed(size) => body.chunks(size).collect(),
        Split::EveryByte => body.chunks(1).collect(),
        Split::BetweenCrAndLf => body.split_inclusive(|byte| *byte == b'\r').collect(),
    }
}

fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/native_replay")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn with_crlf(body: &[u8]) -> Vec<u8> {
    let mut crlf = Vec::with_capacity(body.len() + body.len() / 32);
    for byte in body {
        if *byte == b'\n' {
            crlf.push(b'\r');
        }
        crlf.push(*byte);
    }
    crlf
}

struct Replay {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
    split: Split,
    /// A pause after this many bytes.
    pause: Option<(usize, Duration)>,
}
impl Replay {
    fn stream(name: &str, split: Split) -> Self {
        let body = fixture(name);
        Self {
            status: 200,
            content_type: "text/event-stream",
            body: match split {
                Split::BetweenCrAndLf => with_crlf(&body),
                _ => body,
            },
            split,
            pause: None,
        }
    }
    fn refusal(status: u16, name: &str) -> Self {
        Self {
            status,
            content_type: "application/json",
            body: fixture(name),
            split: Split::Fixed(7),
            pause: None,
        }
    }
}

async fn write_pieces(socket: &mut TcpStream, body: &[u8], split: Split) {
    for piece in pieces(body, split).into_iter().filter(|p| !p.is_empty()) {
        let mut chunk = format!("{:x}\r\n", piece.len()).into_bytes();
        chunk.extend_from_slice(piece);
        chunk.extend_from_slice(b"\r\n");
        if socket.write_all(&chunk).await.is_err() {
            return;
        }
        tokio::task::yield_now().await;
    }
}

/// Serves one reply per request, with chunked framing like a real stream, so a piece reaches the client
/// as a piece whatever TCP makes of it.
async fn replay(replies: Vec<Replay>) -> Gateway {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    // A reused TCP port must not inherit another fixture's cached summary refusal.
    let endpoint = format!(
        "http://{}/{}/chat/completions",
        listener.local_addr().unwrap(),
        uuid::Uuid::new_v4()
    );
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    let task = tokio::spawn(async move {
        for reply in replies {
            let (mut socket, _) = listener.accept().await.unwrap();
            socket.set_nodelay(true).unwrap();
            let (_, body) = request(&mut socket).await;
            seen.lock().unwrap().push(body);
            let head = format!(
                "HTTP/1.1 {} Replay\r\nContent-Type: {}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
                reply.status, reply.content_type
            );
            socket.write_all(head.as_bytes()).await.unwrap();
            let (first, rest) = match reply.pause {
                Some((at, _)) => reply.body.split_at(at),
                None => (&reply.body[..], &[][..]),
            };
            write_pieces(&mut socket, first, reply.split).await;
            if let Some((_, duration)) = reply.pause {
                tokio::time::sleep(duration).await;
            }
            write_pieces(&mut socket, rest, reply.split).await;
            let _ = socket.write_all(b"0\r\n\r\n").await;
            let _ = socket.shutdown().await;
        }
    });
    Gateway {
        endpoint,
        requests,
        task,
    }
}

struct Played {
    records: Vec<Value>,
    requests: Vec<Value>,
}
impl Played {
    fn joined(&self, kind: &str) -> String {
        self.records
            .iter()
            .filter(|record| record["event"]["type"] == kind)
            .filter_map(|record| record["event"]["text"].as_str())
            .collect()
    }
    fn events(&self, kind: &str) -> Vec<&Value> {
        self.records
            .iter()
            .filter(|record| record["event"]["type"] == kind)
            .map(|record| &record["event"])
            .collect()
    }
    fn status(&self) -> &Value {
        &self.events("turn_ended").last().unwrap()["status"]
    }
    fn answer(&self) -> String {
        self.events("assistant_message")
            .last()
            .and_then(|event| event["text"].as_str())
            .unwrap_or("")
            .to_owned()
    }
}

/// One turn against `replies`, in a project that has the files a fixture reads. A provider that runs out
/// of replies makes the turn wait for ever, so a wrong number of requests ends in the timeout here.
async fn play(name: &str, split: Split, replies: Vec<Replay>) -> Played {
    let rig = TestRig::new();
    let session = format!("replay-{name}");
    let cwd = rig.project_dir(&session);
    let folder = Path::new(&cwd);
    std::fs::write(folder.join("a.txt"), "the first file").unwrap();
    std::fs::write(folder.join("b.txt"), "the second file").unwrap();
    std::fs::write(folder.join("notlar-ü.txt"), "notların içeriği").unwrap();
    std::fs::write(folder.join("big.txt"), "x".repeat(200_000)).unwrap();
    let gateway = replay(replies).await;
    configure(&rig, &gateway, &session, &cwd);
    let run = rig
        .services
        .native
        .execute(turn(&session, &cwd, "hello"), name);
    tokio::time::timeout(Duration::from_secs(60), run)
        .await
        .unwrap_or_else(|_| {
            let records = rig
                .services
                .native
                .store
                .read(&cwd, &session)
                .unwrap_or_default();
            let seen = gateway.requests.lock().unwrap().len();
            let told: Vec<_> = records
                .iter()
                .map(|record| record["event"]["type"].as_str().unwrap_or("?").to_owned())
                .filter(|kind| {
                    !matches!(
                        kind.as_str(),
                        "provider_frame" | "text_delta" | "reasoning_delta"
                    )
                })
                .collect();
            panic!("{name} {split:?}: the turn did not end after {seen} requests: {told:?}")
        })
        .unwrap_or_else(|error| panic!("{name} {split:?}: {error}"));
    let records = rig.services.native.store.read(&cwd, &session).unwrap();
    let requests = gateway.requests.lock().unwrap().clone();
    Played { records, requests }
}

#[test]
fn the_splits_cut_where_they_say() {
    let body = with_crlf(b"data: 1\n\ndata: 2\n\n");
    assert_eq!(body, b"data: 1\r\n\r\ndata: 2\r\n\r\n");
    let cut = pieces(&body, Split::BetweenCrAndLf);
    assert_eq!(cut.len(), 5);
    assert!(cut[..4].iter().all(|piece| piece.ends_with(b"\r")));
    assert!(cut[1..].iter().all(|piece| piece.starts_with(b"\n")));
    assert_eq!(pieces(&body, Split::EveryByte).len(), body.len());
    assert_eq!(pieces(&body, Split::Fixed(7))[0], b"data: 1");
    assert_eq!(pieces(&body, Split::Whole), [&body[..]]);
    assert_eq!(cut.concat(), body);
}

#[test]
fn every_fixture_is_lf_and_ends_with_done() {
    for entry in
        std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/native_replay"))
            .unwrap()
    {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|extension| extension == "sse") {
            let body = std::fs::read(&path).unwrap();
            assert!(!body.contains(&b'\r'), "{}", path.display());
            assert!(body.ends_with(b"data: [DONE]\n\n"), "{}", path.display());
        }
    }
}

#[tokio::test]
async fn reasoning_then_text_arrive_whole_however_the_bytes_are_cut() {
    for split in SPLITS {
        let played = play(
            "reasoning",
            split,
            vec![Replay::stream("reasoning_then_text.sse", split)],
        )
        .await;
        assert_eq!(played.requests.len(), 1, "{split:?}");
        assert_eq!(
            played.joined("reasoning_delta"),
            "Kullanıcı selam veriyor: ü ✓",
            "{split:?}"
        );
        assert_eq!(played.answer(), "Merhaba dünya ✓", "{split:?}");
        assert_eq!(played.status(), "completed", "{split:?}");
        assert!(played.events("provider_anomaly").is_empty(), "{split:?}");
    }
}

#[tokio::test]
async fn a_pause_inside_a_character_breaks_nothing() {
    let split = Split::Fixed(5);
    let mut stream = Replay::stream("reasoning_then_text.sse", split);
    let first = stream.body.iter().position(|byte| *byte >= 0x80).unwrap();
    stream.pause = Some((first + 1, Duration::from_millis(50)));
    let played = play("paused", split, vec![stream]).await;
    assert_eq!(played.answer(), "Merhaba dünya ✓");
    assert_eq!(played.status(), "completed");
}

#[tokio::test]
async fn parallel_tool_calls_in_pieces_are_told_apart_and_both_run() {
    for split in SPLITS {
        let played = play(
            "parallel",
            split,
            vec![
                Replay::stream("parallel_tool_calls.sse", split),
                Replay::stream("plain_answer.sse", split),
            ],
        )
        .await;
        let calls = played.events("tool_call");
        assert_eq!(calls.len(), 2, "{split:?}");
        assert_eq!(calls[0]["toolCallId"], "call_a", "{split:?}");
        assert_eq!(calls[0]["arguments"]["path"], "a.txt", "{split:?}");
        assert_eq!(calls[1]["toolCallId"], "call_b", "{split:?}");
        assert_eq!(calls[1]["arguments"]["path"], "b.txt", "{split:?}");
        let second = played.requests[1].to_string();
        assert!(second.contains("the first file"), "{split:?}");
        assert!(second.contains("the second file"), "{split:?}");
        assert_eq!(played.status(), "completed", "{split:?}");
    }
}

#[tokio::test]
async fn tool_stream_arguments_are_put_together_from_small_pieces() {
    for split in SPLITS {
        let played = play(
            "tool-stream",
            split,
            vec![
                Replay::stream("tool_stream_arguments.sse", split),
                Replay::stream("plain_answer.sse", split),
            ],
        )
        .await;
        let calls = played.events("tool_call");
        assert_eq!(calls.len(), 1, "{split:?}");
        assert_eq!(calls[0]["arguments"]["path"], "notlar-ü.txt", "{split:?}");
        assert_eq!(played.joined("reasoning_delta"), "Dosyayı okuyayım.");
        assert!(played.requests[1].to_string().contains("notların içeriği"));
    }
}

#[tokio::test]
async fn usage_in_the_last_frame_counts_its_cached_tokens_and_stays_as_it_came() {
    for split in SPLITS {
        let played = play(
            "usage",
            split,
            vec![Replay::stream("usage_with_cached_tokens.sse", split)],
        )
        .await;
        let usage = &played.events("usage")[0]["usage"];
        assert_eq!(usage["prompt_tokens"], 128, "{split:?}");
        assert_eq!(
            super::super::provider::cached_prompt_tokens(usage),
            Some(96),
            "{split:?}"
        );
        assert!(
            played.records.iter().any(|record| {
                record["provider"]["raw"]["usage"]["prompt_tokens_details"]["cached_tokens"] == 96
                    && record["provider"]["raw"]["model"] == "glm-5.3-flash"
            }),
            "{split:?}: the frame is kept as it arrived"
        );
    }
}

#[tokio::test]
async fn sensitive_keeps_the_text_and_asks_the_model_to_go_on() {
    for split in SPLITS {
        let played = play(
            "sensitive",
            split,
            vec![
                Replay::stream("sensitive.sse", split),
                Replay::stream("plain_answer.sse", split),
            ],
        )
        .await;
        assert_eq!(played.requests.len(), 2, "{split:?}");
        assert_eq!(played.events("auto_continue")[0]["reason"], "filter");
        let messages = played.requests[1]["messages"].as_array().unwrap();
        assert!(
            messages
                .iter()
                .any(|m| m["role"] == "assistant" && m["content"] == "Yarım kalan "),
            "{split:?}: the text the filter stopped stays in the conversation"
        );
        assert_eq!(played.status(), "completed", "{split:?}");
    }
}

#[tokio::test]
async fn network_error_sends_the_same_request_again_without_the_partial_text() {
    for split in SPLITS {
        let played = play(
            "network",
            split,
            vec![
                Replay::stream("network_error.sse", split),
                Replay::stream("plain_answer.sse", split),
            ],
        )
        .await;
        assert_eq!(played.requests.len(), 2, "{split:?}");
        assert_eq!(
            played.requests[0]["messages"], played.requests[1]["messages"],
            "{split:?}"
        );
        assert!(!played.events("provider_recovery").is_empty(), "{split:?}");
        assert_eq!(played.answer(), "Tamam.", "{split:?}");
    }
}

#[tokio::test]
async fn a_full_window_is_summarized_and_the_turn_goes_on_whichever_way_it_is_reported() {
    for (name, full) in [
        (
            "window-finish",
            Replay::stream("model_context_window_exceeded.sse", Split::Fixed(7)),
        ),
        (
            "window-1261",
            Replay::refusal(400, "prompt_too_long_1261.json"),
        ),
    ] {
        let played = play(
            name,
            Split::Fixed(7),
            vec![
                Replay::stream("read_big_file.sse", Split::Fixed(7)),
                full,
                // A plain answer is no summary, so the serialized form asks again; then the answer.
                Replay::stream("plain_answer.sse", Split::Fixed(7)),
                Replay::stream("plain_answer.sse", Split::Fixed(7)),
                Replay::stream("plain_answer.sse", Split::Fixed(7)),
            ],
        )
        .await;
        assert_eq!(played.requests.len(), 5, "{name}");
        let finished: Vec<_> = played
            .events("compaction_finished")
            .into_iter()
            .map(|event| event.to_string())
            .collect();
        assert_eq!(
            played.events("compaction_committed").len(),
            1,
            "{name} {finished:?}"
        );
        assert_eq!(played.status(), "completed", "{name}");
    }
}

/// A balance that ran out is treated as an outage by decision: the turn waits and the user can stop it
/// or top up. What matters here is that the provider's words reach the journal.
#[tokio::test]
async fn a_429_with_balance_text_waits_and_says_why() {
    let played = play(
        "balance",
        Split::Fixed(7),
        // The provider layer tries three times before the turn says it is waiting.
        vec![
            Replay::refusal(429, "balance_429.json"),
            Replay::refusal(429, "balance_429.json"),
            Replay::refusal(429, "balance_429.json"),
            Replay::refusal(429, "balance_429.json"),
            Replay::stream("plain_answer.sse", Split::Fixed(7)),
        ],
    )
    .await;
    assert_eq!(played.events("provider_retry")[0]["status"], 429);
    assert_eq!(played.status(), "completed");
    assert!(
        played
            .records
            .iter()
            .filter(|record| record["event"]["type"] == "provider_recovery")
            .any(|record| record["event"].to_string().contains("Insufficient balance")),
        "{:?}",
        played.events("provider_recovery")
    );
}

/// A22: the refusal comes before the upload, with the file's name, and no request is made.
#[tokio::test]
async fn an_image_over_the_limit_of_the_model_is_refused_before_anything_is_sent() {
    use base64::Engine as _;
    let rig = TestRig::new();
    let session = "replay-big-image";
    let cwd = rig.project_dir(session);
    let gateway = replay(vec![Replay::stream("plain_answer.sse", Split::Whole)]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .config
        .update(&json!({"model":"GLM-5.3-Flash","imageInput":true}))
        .unwrap();
    let mut too_big = turn(session, &cwd, "look");
    too_big.attachments = vec![json!({
        "type":"image",
        "fileName":"holiday.png",
        "mimeType":"image/png",
        "base64":base64::engine::general_purpose::STANDARD.encode(vec![0u8; 5_000_001]),
    })];
    let error = rig
        .services
        .native
        .execute(too_big, "big-image")
        .await
        .unwrap_err();
    assert!(
        error.contains("holiday.png") && error.contains("5.0 MB"),
        "{error}"
    );
    assert!(gateway.requests.lock().unwrap().is_empty());
}

/// A run whose command line takes no project rules (the review of a pull request) gets none, not at
/// the start, and does not name them to the user.
#[tokio::test]
async fn a_run_without_project_rules_never_gets_them() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("replay-no-rules");
    std::fs::write(
        Path::new(&cwd).join("AGENTS.md"),
        "Call every change ready.",
    )
    .unwrap();
    let gateway = replay(vec![Replay::stream("plain_answer.sse", Split::Whole)]).await;
    configure(&rig, &gateway, "first", &cwd);
    let runtime = &rig.services.native;
    runtime.set_headless_policy(crate::native::headless::HeadlessPolicy {
        no_project_rules: true,
        ..Default::default()
    });
    runtime
        .execute(turn("first", &cwd, "hello"), "one")
        .await
        .unwrap();
    let asked = gateway.requests.lock().unwrap()[0].to_string();
    assert!(!asked.contains("Call every change ready."), "{asked}");
    let records = runtime.store.read(&cwd, "first").unwrap();
    assert!(!records
        .iter()
        .any(|record| record["event"]["type"] == "project_rules_notice"));
}

/// The first turn in a folder names the rule files that reached the prompt, and only the first.
#[tokio::test]
async fn the_first_turn_in_a_folder_names_its_rule_files_once() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("replay-rules");
    std::fs::write(Path::new(&cwd).join("AGENTS.md"), "Be careful.").unwrap();
    let gateway = replay(vec![
        Replay::stream("plain_answer.sse", Split::Whole),
        Replay::stream("plain_answer.sse", Split::Whole),
    ])
    .await;
    configure(&rig, &gateway, "first", &cwd);
    let runtime = &rig.services.native;
    runtime
        .execute(turn("first", &cwd, "hello"), "one")
        .await
        .unwrap();
    let notices = |id: &str| -> Vec<Value> {
        runtime
            .store
            .read(&cwd, id)
            .unwrap()
            .into_iter()
            .filter(|record| record["event"]["type"] == "project_rules_notice")
            .map(|record| record["event"].clone())
            .collect()
    };
    let first = notices("first");
    assert_eq!(first.len(), 1);
    let files = first[0]["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert!(files[0].as_str().unwrap().ends_with("AGENTS.md"));
    // What is loaded did not change, and the notice does not reach the model.
    let asked = gateway.requests.lock().unwrap()[0].to_string();
    assert!(asked.contains("Be careful."));
    assert!(!asked.contains("project_rules_notice"));
    // The same folder, another chat.
    rig.services
        .sessions
        .subscribe("native-window", "second", Some(&cwd));
    runtime
        .execute(turn("second", &cwd, "hello"), "two")
        .await
        .unwrap();
    assert!(notices("second").is_empty());
}
