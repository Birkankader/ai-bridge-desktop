//! A live model against a server on this computer that speaks the protocols' own frames.

use super::*;
use tokio::net::TcpListener;
use tokio_tungstenite::accept_hdr_async;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

const PICTURE: &str = "data:image/jpeg;base64,AAAA";

/// What the server does about a frame.
enum Do {
    Say(Value),
    HangUp,
}

struct Server {
    port: u16,
    /// Each frame, with the number of the line it came on.
    seen: Arc<Mutex<Vec<(usize, Value)>>>,
    /// Each line's address and headers.
    heads: Arc<Mutex<Vec<String>>>,
}

impl Server {
    async fn start(
        greeting: Option<Value>,
        answer: impl Fn(usize, &Value) -> Vec<Do> + Send + Sync + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (seen, heads) = (Arc::default(), Arc::default());
        let server = Self { port, seen, heads };
        let (seen, heads) = (server.seen.clone(), server.heads.clone());
        let answer = Arc::new(answer);
        tokio::spawn(async move {
            for line in 0.. {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let (seen, heads, answer) = (seen.clone(), heads.clone(), answer.clone());
                let greeting = greeting.clone();
                tokio::spawn(async move {
                    let note = |request: &Request, response: Response| {
                        lock(&heads).push(format!("{} {:?}", request.uri(), request.headers()));
                        Ok(response)
                    };
                    #[allow(clippy::result_large_err)]
                    let mut socket = accept_hdr_async(stream, note).await.unwrap();
                    if let Some(greeting) = greeting {
                        let _ = socket.send(Message::text(greeting.to_string())).await;
                    }
                    while let Some(Ok(message)) = socket.next().await {
                        let Ok(text) = message.to_text() else {
                            continue;
                        };
                        let Ok(frame) = serde_json::from_str::<Value>(text) else {
                            continue;
                        };
                        let doing = answer(line, &frame);
                        lock(&seen).push((line, frame));
                        for one in doing {
                            match one {
                                Do::Say(event) => {
                                    let _ = socket.send(Message::text(event.to_string())).await;
                                }
                                Do::HangUp => return,
                            }
                        }
                    }
                });
            }
        });
        server
    }

    fn profile(&self, base: &str) -> Profile {
        Profile {
            id: "p".into(),
            public: json!({
                "endpoint": format!("http://127.0.0.1:{}{base}/chat/completions", self.port),
                "headers": { "X-Team": "maps" }, "imageInput": true,
            }),
            api_key: "sk-test".into(),
            simulation: None,
            oauth: None,
        }
    }

    fn frames(&self, line: usize) -> Vec<Value> {
        let seen = lock(&self.seen);
        let on = seen.iter().filter(|(at, _)| *at == line);
        on.map(|(_, frame)| frame.clone()).collect()
    }

    fn types(&self, line: usize) -> Vec<String> {
        let kind = |frame: &Value| frame["type"].as_str().unwrap_or_default().to_owned();
        self.frames(line).iter().map(kind).collect()
    }
}

struct Listener {
    sounds: Arc<Mutex<Vec<Sound>>>,
}

fn speaker() -> (Listener, Speaker) {
    let sounds: Arc<Mutex<Vec<Sound>>> = Arc::default();
    let heard = Listener {
        sounds: sounds.clone(),
    };
    (heard, Arc::new(move |sound| lock(&sounds).push(sound)))
}

fn asked(sound: &[u8]) -> Vec<Value> {
    use base64::Engine;
    let sound = base64::engine::general_purpose::STANDARD.encode(sound);
    let mut message = mind::user_message("(sound)\n<screen>one</screen>".into(), Some(PICTURE));
    message[VOICE] = json!(sound);
    vec![
        json!({ "role": "system", "content": "the setup has it" }),
        json!({ "role": "user", "content": "an earlier command" }),
        json!({ "role": "assistant", "content": "An earlier answer." }),
        message,
    ]
}

fn done(usage: (u64, u64)) -> Do {
    Do::Say(
        json!({ "type": "response.done", "response": { "status": "completed", "output": [],
        "usage": { "input_tokens": usage.0, "output_tokens": usage.1 } } }),
    )
}

async fn reply(
    mind: &LiveMind,
    messages: &[Value],
    cancel: &Arc<AtomicBool>,
) -> (Result<Reply, String>, Vec<(usize, Value)>) {
    let (steps, mut coming) = unbounded_channel();
    let answer = mind
        .reply("s", messages.to_vec(), steps, cancel.clone())
        .await;
    let mut given = Vec::new();
    while let Ok(step) = coming.try_recv() {
        given.push(step);
    }
    (answer, given)
}

#[tokio::test]
async fn it_hears_sees_speaks_and_acts_on_one_line() {
    let server = Server::start(Some(json!({ "type": "session.created" })), |_, frame| {
        if frame["type"] != "response.create" {
            return Vec::new();
        }
        let piece = |delta: &str| {
            Do::Say(json!({ "type": "response.function_call_arguments.delta", "output_index": 1, "delta": delta }))
        };
        vec![
            Do::Say(json!({ "type": "response.output_audio_transcript.delta", "delta": "Açıyorum." })),
            Do::Say(json!({ "type": "response.output_audio.delta", "delta": "QUJD" })),
            Do::Say(json!({ "type": "conversation.item.input_audio_transcription.completed", "transcript": "not defterini aç" })),
            Do::Say(json!({ "type": "response.output_item.added", "output_index": 1,
                "item": { "type": "function_call", "call_id": "c1", "name": "act" } })),
            piece("{\"steps\":[{\"do\":\"open_app\",\"name\":\"Notepad\"},"),
            piece("{\"do\":\"wait\",\"seconds\":1}],\"finish\":\"\"}"),
            Do::Say(json!({ "type": "response.function_call_arguments.done", "output_index": 1, "call_id": "c1", "name": "act",
                "arguments": "{\"steps\":[{\"do\":\"open_app\",\"name\":\"Notepad\"},{\"do\":\"wait\",\"seconds\":1}],\"finish\":\"\"}" })),
            done((1_000, 50)),
        ]
    })
    .await;
    let (heard, speaker) = speaker();
    let mind =
        LiveMind::open(&server.profile("/v1"), "live-1", "Be brief.", Some(speaker)).unwrap();
    mind.hear(&[1, 0, 2, 0]);
    mind.hear(&[3, 0, 4, 0]);
    let cancel = Arc::default();
    let mut messages = asked(&[1, 0, 2, 0, 3, 0, 4, 0]);
    let (answer, steps) = reply(&mind, &messages, &cancel).await;
    let answer = answer.unwrap();
    assert_eq!(
        answer.calls.len(),
        1,
        "told in three ways, it is one call: {answer:?}"
    );
    assert_eq!(answer.calls[0].2["steps"][1]["do"], "wait");
    assert_eq!(answer.text, "Açıyorum.");
    assert!(answer.spoken);
    assert_eq!(
        steps
            .iter()
            .map(|(act, step)| (*act, step["do"].as_str().unwrap()))
            .collect::<Vec<_>>(),
        [(0, "open_app"), (0, "wait")]
    );
    assert_eq!(*lock(&heard.sounds), [Sound::Play("QUJD".into())]);
    assert_eq!(mind.heard().as_deref(), Some("not defterini aç"));
    assert_eq!(
        mind.used(),
        Used {
            read: 1_000,
            written: 50
        }
    );
    // The sound was sent as it was spoken, once, and nothing the setup has was told again.
    assert_eq!(
        server.types(0),
        [
            "session.update",
            "input_audio_buffer.append",
            "input_audio_buffer.append",
            "input_audio_buffer.commit",
            "conversation.item.create",
            "response.create"
        ]
    );
    // The key is in a header alone.
    let head = lock(&server.heads)[0].clone();
    assert!(
        head.starts_with("/v1/realtime?model=live-1 ") && head.contains("x-team"),
        "{head}"
    );
    assert!(head.contains("Bearer sk-test"), "{head}");

    messages.push(answer.message.clone());
    messages.push(json!({ "role": "tool", "tool_call_id": "c1", "content": "opened" }));
    messages.push(mind::user_message("The screen now.".into(), Some(PICTURE)));
    reply(&mind, &messages, &cancel).await.0.unwrap();
    let second = server.frames(0)[6..].to_vec();
    assert_eq!(
        second[0]["item"],
        json!({ "type": "function_call_output", "call_id": "c1", "output": "opened" })
    );
    assert_eq!(second[1]["type"], "conversation.item.delete");
    assert_eq!(second[2]["item"]["content"][1]["image_url"], PICTURE);
    assert_eq!(second.len(), 4, "its own answer is not told to it");
}

#[tokio::test]
async fn an_answer_that_is_stopped_leaves_the_line_for_the_next() {
    let server = Server::start(None, |_, frame| match frame["type"].as_str() {
        Some("response.create") if frame["n"].is_null() => vec![Do::Say(
            json!({ "type": "response.output_audio.delta", "delta": "QUJD" }),
        )],
        Some("response.cancel") => vec![Do::Say(
            json!({ "type": "response.done", "response": { "status": "cancelled", "usage": { "input_tokens": 9, "output_tokens": 1 } } }),
        )],
        _ => Vec::new(),
    })
    .await;
    let (heard, speaker) = speaker();
    let mind = LiveMind::open(&server.profile("/v1"), "m", "x", Some(speaker)).unwrap();
    mind.hear(&[0, 0]);
    let cancel: Arc<AtomicBool> = Arc::default();
    let stop = cancel.clone();
    let sounds = heard.sounds.clone();
    tokio::spawn(async move {
        while lock(&sounds).is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        stop.store(true, Ordering::Release);
    });
    let (answer, _) = reply(&mind, &asked(&[0, 0]), &cancel).await;
    assert!(answer.is_err());
    assert_eq!(lock(&heard.sounds).last(), Some(&Sound::Hush));
    assert_eq!(
        mind.used().total(),
        10,
        "what was written so far is paid for"
    );
    assert!(!mind.talk.lock().await.over);
    assert_eq!(lock(&server.heads).len(), 1);
}

#[tokio::test]
async fn a_line_that_ended_is_opened_again_and_told_everything() {
    let server = Server::start(
        Some(json!({ "type": "session.created" })),
        |line, frame| match (line, frame["type"].as_str()) {
            (0, Some("response.create")) => vec![Do::HangUp],
            (_, Some("response.create")) => vec![
                Do::Say(json!({ "type": "response.output_text.delta", "delta": "Tamam." })),
                done((0, 0)),
            ],
            _ => Vec::new(),
        },
    )
    .await;
    let mind = LiveMind::open(&server.profile("/v1"), "m", "x", None).unwrap();
    mind.hear(&[1, 0, 2, 0]);
    let (answer, _) = reply(&mind, &asked(&[1, 0, 2, 0]), &Arc::default()).await;
    let answer = answer.unwrap();
    assert_eq!((answer.text.as_str(), answer.spoken), ("Tamam.", false));
    assert_eq!(
        server.types(1),
        [
            "session.update",
            "input_audio_buffer.clear",
            "input_audio_buffer.append",
            "input_audio_buffer.commit",
            "conversation.item.create",
            "response.create"
        ]
    );
}

#[tokio::test]
async fn gemini_is_waited_for_and_goes_on_from_its_results() {
    let server = Server::start(None, |_, frame| {
        if frame["setup"].is_object() {
            return vec![Do::Say(json!({ "setupComplete": {} }))];
        }
        if !frame["realtimeInput"]["activityEnd"].is_null() {
            return vec![
                Do::Say(json!({ "serverContent": { "inputTranscription": { "text": "aşağı " } } })),
                Do::Say(json!({ "serverContent": { "inputTranscription": { "text": "in" } } })),
                Do::Say(
                    json!({ "toolCall": { "functionCalls": [{ "id": "g1", "name": "act",
                    "args": { "steps": [{ "do": "scroll" }] } }] },
                    "usageMetadata": { "promptTokenCount": 100, "responseTokenCount": 5 } }),
                ),
            ];
        }
        if frame["toolResponse"].is_object() {
            return vec![
                // The end of the turn before, late.
                Do::Say(json!({ "serverContent": { "turnComplete": true } })),
                Do::Say(
                    json!({ "serverContent": { "outputTranscription": { "text": "İndim." } } }),
                ),
                Do::Say(json!({ "serverContent": { "turnComplete": true } })),
            ];
        }
        Vec::new()
    })
    .await;
    let mind = LiveMind::open(&server.profile("/v1beta/openai"), "g-live", "x", None).unwrap();
    mind.hear(&[0, 0]);
    let mut messages = asked(&[0, 0]);
    let (answer, steps) = reply(&mind, &messages, &Arc::default()).await;
    let answer = answer.unwrap();
    assert_eq!(steps.len(), 1);
    assert_eq!(mind.heard().as_deref(), Some("aşağı in"));
    assert_eq!(mind.used().total(), 105);
    messages.push(answer.message);
    messages.push(json!({ "role": "tool", "tool_call_id": "g1", "content": "scrolled" }));
    messages.push(mind::user_message("The screen now.".into(), Some(PICTURE)));
    let (answer, _) = reply(&mind, &messages, &Arc::default()).await;
    assert_eq!(answer.unwrap().text, "İndim.");
    let last = server.frames(0).pop().unwrap();
    let result = &last["toolResponse"]["functionResponses"][0];
    assert_eq!(
        (&result["id"], &result["name"]),
        (&json!("g1"), &json!("act"))
    );
    let head = lock(&server.heads)[0].clone();
    assert!(
        !head.split(' ').next().unwrap().contains("sk-test"),
        "{head}"
    );
    assert!(head.contains("x-goog-api-key"), "{head}");
}

#[tokio::test]
async fn what_a_server_refuses_is_told_without_the_key() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buffer = [0; 4096];
            let _ = stream.read(&mut buffer).await;
            let body = "{\"error\":{\"message\":\"No access for sk-test\"}}";
            let answer = format!(
                "HTTP/1.1 403 Forbidden\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(answer.as_bytes()).await;
        }
    });
    let mut profile = Server::start(None, |_, _| Vec::new()).await.profile("/v1");
    profile.public["endpoint"] = json!(format!("http://127.0.0.1:{port}/v1/chat/completions"));
    let mind = LiveMind::open(&profile, "m", "x", None).unwrap();
    let error = reply(&mind, &asked(&[0, 0]), &Arc::default())
        .await
        .0
        .unwrap_err();
    assert!(
        error.contains("403") && error.contains("No access for [redacted]"),
        "{error}"
    );
}

#[tokio::test]
async fn a_server_that_says_nothing_is_not_waited_for_forever() {
    let server = Server::start(None, |_, _| Vec::new()).await;
    let mind = LiveMind::open(&server.profile("/v1"), "m", "x", None).unwrap();
    let answer = reply(&mind, &asked(&[0, 0]), &Arc::default()).await.0;
    assert!(answer.unwrap_err().contains("did not answer"));
    let error = json!({ "type": "error", "error": { "message": "bad model" } });
    let server = Server::start(Some(error), |_, _| Vec::new()).await;
    let mind = LiveMind::open(&server.profile("/v1"), "m", "x", None).unwrap();
    let answer = reply(&mind, &asked(&[0, 0]), &Arc::default()).await.0;
    assert_eq!(answer.unwrap_err(), "The live model m: bad model");
}
