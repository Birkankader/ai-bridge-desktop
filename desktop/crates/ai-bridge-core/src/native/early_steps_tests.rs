//! Screen steps that run while the model still writes them (`native::early_steps`), through the real
//! loop: a paced gateway that waits in the middle of a reply until the helper has been called, and a
//! stdio fixture that writes down what it was asked.
use super::super::mcp::{computer_use::SERVER_ID, model_name};
use super::*;
use std::path::{Path, PathBuf};

const INIT: &str = r#"{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"computer-use","version":"1"}}"#;
const TOOLS: &str = r#"{"tools":[{"name":"run_steps","inputSchema":{"type":"object","properties":{"steps":{"type":"array","minItems":1,"maxItems":20,"items":{"type":"object","properties":{"tool":{"type":"string","enum":["type","key"]}},"required":["tool"]}},"then":{"type":"string"}},"required":["steps"]}}]}"#;

/// Answers `run_steps` as the helper does, one line a step, numbered on from `ran`. A step with the text
/// `fail` fails, one with `die` ends the program before it answers. Every call is a line of `calls.log`.
fn fixture(directory: &Path) -> (String, Vec<String>) {
    let log = directory.join("calls.log");
    std::fs::write(&log, "").unwrap();
    let fill = |script: &str| {
        script
            .replace("@INIT@", INIT)
            .replace("@TOOLS@", TOOLS)
            .replace("@LOG@", &log.to_string_lossy())
    };
    if cfg!(windows) {
        let script = directory.join("computer-use.ps1");
        std::fs::write(
            &script,
            fill(
                r#"Import-Module Microsoft.PowerShell.Utility
while($line=[Console]::ReadLine()) {
  $id=[regex]::Match($line,'"id":(\d+)')
  if(-not $id.Success) { continue }
  $result='{"tools":[]}'
  if($line.Contains('"initialize"')) { $result='@INIT@' }
  elseif($line.Contains('tools/list')) { $result='@TOOLS@' }
  elseif($line.Contains('tools/call')) {
    [IO.File]::AppendAllText('@LOG@', $line + "`n")
    if($line.Contains('"text":"die"')) { exit 1 }
    $ran=[regex]::Match($line,'"ran":(\d+)')
    $at=0; if($ran.Success) { $at=[int]$ran.Groups[1].Value }
    $said='Done.'; $word=''; if($line.Contains('"text":"fail"')) { $said='broken'; $word=' failed' }
    $lines=@()
    foreach($step in [regex]::Matches($line,'"tool":"(\w+)"')) {
      $at++; $lines+=("$at. " + $step.Groups[1].Value + $word + ": $said")
    }
    if(-not $line.Contains('"then":"nothing"')) { $lines+='LOOK' }
    $result='{"content":[{"type":"text","text":"' + ($lines -join '\n') + '"}]}'
  }
  [Console]::WriteLine('{"jsonrpc":"2.0","id":' + $id.Groups[1].Value + ',"result":' + $result + '}')
}
"#,
            ),
        )
        .unwrap();
        (
            PathBuf::from(std::env::var("SystemRoot").unwrap())
                .join("System32/WindowsPowerShell/v1.0/powershell.exe")
                .to_string_lossy()
                .into_owned(),
            [
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                &script.to_string_lossy(),
            ]
            .map(str::to_owned)
            .to_vec(),
        )
    } else {
        let script = directory.join("computer-use.sh");
        std::fs::write(
            &script,
            fill(
                r#"while IFS= read -r line; do
id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
[ -z "$id" ] && continue
result='{"tools":[]}'
case "$line" in
*'"initialize"'*) result='@INIT@' ;;
*'tools/list'*) result='@TOOLS@' ;;
*'tools/call'*)
  printf '%s\n' "$line" >> '@LOG@'
  case "$line" in *'"text":"die"'*) exit 1 ;; esac
  at=$(printf '%s' "$line" | sed -n 's/.*"ran":\([0-9]*\).*/\1/p')
  at=${at:-0}
  said='Done.'; word=''
  case "$line" in *'"text":"fail"'*) said='broken'; word=' failed' ;; esac
  text=''
  for tool in $(printf '%s' "$line" | grep -o '"tool":"[a-z]*"' | cut -d'"' -f4); do
    at=$((at + 1)); text="$text${text:+\\n}$at. $tool$word: $said"
  done
  case "$line" in *'"then":"nothing"'*) ;; *) text="$text${text:+\\n}LOOK" ;; esac
  result='{"content":[{"type":"text","text":"'"$text"'"}]}' ;;
esac
printf '%s\n' '{"jsonrpc":"2.0","id":'"$id"',"result":'"$result"'}'
done
"#,
            ),
        )
        .unwrap();
        (
            "/bin/sh".to_owned(),
            vec![script.to_string_lossy().into_owned()],
        )
    }
}

/// One part of a reply on its way.
enum Part {
    Send(String),
    /// Goes on once the helper was called this often.
    AfterCalls(usize),
    Pause(Duration),
    /// The connection ends here, in the middle of the reply.
    Cut,
    /// Nothing more comes, until the app gives up.
    Hold,
}

struct Stage {
    rig: TestRig,
    cwd: String,
    session: &'static str,
    helper: tempfile::TempDir,
    gateway: Gateway,
}

fn logged(directory: &Path) -> Vec<Value> {
    std::fs::read_to_string(directory.join("calls.log"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["params"]["arguments"].clone())
        .collect()
}

async fn paced(replies: Vec<Vec<Part>>, helper: &Path) -> Gateway {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = format!(
        "http://{}/exact/chat/completions",
        listener.local_addr().unwrap()
    );
    let requests = Arc::new(Mutex::new(Vec::new()));
    let (seen, helper) = (requests.clone(), helper.to_owned());
    let task = tokio::spawn(async move {
        for reply in replies {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (_, body) = request(&mut socket).await;
            seen.lock().unwrap().push(body);
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
            socket.write_all(head.as_bytes()).await.unwrap();
            let mut ended = true;
            for part in reply {
                match part {
                    Part::Send(text) => {
                        let chunk = format!("{:x}\r\n{text}\r\n", text.len());
                        let _ = socket.write_all(chunk.as_bytes()).await;
                    }
                    Part::AfterCalls(count) => {
                        tokio::time::timeout(Duration::from_secs(60), async {
                            while logged(&helper).len() < count {
                                tokio::time::sleep(Duration::from_millis(5)).await;
                            }
                        })
                        .await
                        .expect("no step ran while the reply was being written");
                    }
                    Part::Pause(time) => tokio::time::sleep(time).await,
                    Part::Cut => {
                        ended = false;
                        break;
                    }
                    Part::Hold => {
                        ended = false;
                        let mut buffer = [0; 64];
                        while matches!(socket.read(&mut buffer).await, Ok(n) if n > 0) {}
                    }
                }
            }
            if ended {
                let _ = socket.write_all(b"0\r\n\r\n").await;
            }
        }
    });
    Gateway {
        endpoint,
        requests,
        task,
    }
}

fn frame(value: Value) -> Part {
    Part::Send(format!("data: {value}\n\n"))
}
/// The call begins, with the first part of its arguments.
fn opens(arguments: &str) -> Part {
    frame(
        json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"steps","type":"function","function":{"name":model_name(SERVER_ID, "run_steps"),"arguments":arguments}}]}}]}),
    )
}
fn ends(arguments: &str, reason: &str) -> Part {
    let last = json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":arguments}}]},"finish_reason":reason}]});
    Part::Send(format!("data: {last}\n\ndata: [DONE]\n\n"))
}
fn says(text: &str) -> Vec<Part> {
    let reply = json!({"choices":[{"index":0,"delta":{"content":text},"finish_reason":"stop"}]});
    vec![Part::Send(format!("data: {reply}\n\ndata: [DONE]\n\n"))]
}

impl Stage {
    async fn new(session: &'static str, handed_over: bool, replies: Vec<Vec<Part>>) -> Self {
        let rig = TestRig::new();
        let cwd = rig.project_dir(session);
        let helper = tempfile::tempdir().unwrap();
        *super::super::lock(&rig.services.native.mcp.computer_use_fixture) =
            Some(fixture(helper.path()));
        let gateway = paced(replies, helper.path()).await;
        configure(&rig, &gateway, session, &cwd);
        std::fs::write(
            rig.paths.settings_file(),
            format!(
                "export default {{\"computerUse\":true,\"computerUseFullControl\":{handed_over}}};\n"
            ),
        )
        .unwrap();
        Self {
            rig,
            cwd,
            session,
            helper,
            gateway,
        }
    }
    async fn run(&self, text: &str, task: &str) -> Result<(), String> {
        self.rig
            .services
            .native
            .execute(turn(self.session, &self.cwd, text), task)
            .await
            .map(|_| ())
    }
    fn calls(&self) -> Vec<Value> {
        logged(self.helper.path())
    }
    fn records(&self) -> Vec<Value> {
        self.rig
            .services
            .native
            .store
            .read(&self.cwd, self.session)
            .unwrap()
    }
    fn of(&self, kind: &str) -> Vec<Value> {
        self.records()
            .into_iter()
            .map(|record| record["event"].clone())
            .filter(|event| event["type"] == kind)
            .collect()
    }
    /// Everything a request says.
    fn sent(&self, request: usize) -> String {
        self.gateway.requests.lock().unwrap()[request]["messages"].to_string()
    }
    /// What the model reads as the result of its newest call, and the arguments of that call.
    fn told(&self, request: usize) -> (Value, String) {
        let requests = self.gateway.requests.lock().unwrap();
        let messages = requests[request]["messages"].as_array().unwrap();
        let call = messages
            .iter()
            .rfind(|message| message["tool_calls"].is_array())
            .unwrap();
        let result = messages
            .iter()
            .rfind(|message| message["role"] == "tool")
            .unwrap();
        assert_eq!(result["tool_call_id"], call["tool_calls"][0]["id"]);
        let arguments = call["tool_calls"][0]["function"]["arguments"]
            .as_str()
            .unwrap();
        (
            serde_json::from_str(arguments).unwrap_or(Value::Null),
            result["content"].to_string(),
        )
    }
}

/// The steps of every call the helper got, in order.
fn steps(calls: &[Value]) -> Vec<Value> {
    calls
        .iter()
        .flat_map(|call| call["steps"].as_array().cloned().unwrap_or_default())
        .collect()
}

#[tokio::test]
async fn a_step_runs_while_the_reply_is_written_and_the_call_does_the_rest() {
    let stage = Stage::new(
        "early-steps",
        true,
        vec![
            vec![
                opens(r#"{"steps":[{"tool":"type","text":"a"}"#),
                Part::AfterCalls(1),
                ends(
                    r#",{"tool":"key","key":"enter"}],"then":"look"}"#,
                    "tool_calls",
                ),
            ],
            says("done"),
        ],
    )
    .await;
    stage.run("type a", "early").await.unwrap();

    let calls = stage.calls();
    assert_eq!(
        calls[0],
        json!({"steps":[{"tool":"type","text":"a"}],"then":"nothing"})
    );
    // Each step once, and one look, whether the last step was early too or part of the call.
    assert_eq!(
        steps(&calls),
        vec![
            json!({"tool":"type","text":"a"}),
            json!({"tool":"key","key":"enter"})
        ]
    );
    let looks = calls.iter().filter(|call| call["then"] == "look").count();
    assert_eq!(
        (looks, calls.last().unwrap()["then"].as_str()),
        (1, Some("look"))
    );

    assert!(stage.of("permission_requested").is_empty());
    let result = &stage.of("tool_result")[0];
    assert_eq!(result["isError"], false, "{result}");
    assert!(result["mcp"]["earlySteps"].as_u64().unwrap() >= 1);
    let (_, told) = stage.told(1);
    assert!(
        told.contains(r"1. type: Done.") && told.contains("2. key: Done.") && told.contains("LOOK"),
        "{told}"
    );
    // It is on record before the server heard of it, and before the reply was whole.
    let records = stage.records();
    let at = |kind: &str| {
        records
            .iter()
            .position(|record| record["event"]["type"] == kind)
            .unwrap()
    };
    assert_eq!(records[at("early_step")]["event"]["phase"], "started");
    assert!(at("early_step") < at("assistant_message"));
}

#[tokio::test]
async fn a_failed_step_leaves_the_rest_undone_and_the_look_still_comes() {
    let stage = Stage::new(
        "early-steps-failed",
        true,
        vec![
            vec![
                opens(r#"{"steps":[{"tool":"type","text":"fail"}"#),
                Part::AfterCalls(1),
                ends(r#",{"tool":"key","key":"enter"}]}"#, "tool_calls"),
            ],
            says("done"),
        ],
    )
    .await;
    stage.run("type", "early").await.unwrap();
    assert_eq!(stage.calls()[1..], [json!({"steps":[],"ran":1})]);
    let (_, told) = stage.told(1);
    assert!(
        told.contains("1. type failed: broken")
            && told.contains("The 1 steps after it were not run.")
            && told.contains("LOOK"),
        "{told}"
    );
}

#[tokio::test]
async fn a_reply_that_breaks_off_is_asked_for_again_with_what_ran() {
    let stage = Stage::new(
        "early-steps-cut",
        true,
        vec![
            vec![
                opens(r#"{"steps":[{"tool":"type","text":"a"},"#),
                Part::AfterCalls(1),
                Part::Pause(Duration::from_millis(200)),
                Part::Cut,
            ],
            says("done"),
        ],
    )
    .await;
    stage.run("type a", "early").await.unwrap();
    assert_eq!(stage.calls().len(), 1, "a step that ran is not sent again");
    let (call, told) = stage.told(1);
    assert_eq!(call["steps"], json!([{"tool":"type","text":"a"}]));
    assert!(
        told.contains("broke off") && told.contains("1. type: Done."),
        "{told}"
    );
}

#[tokio::test]
async fn a_reply_the_output_limit_cut_says_what_ran() {
    let stage = Stage::new(
        "early-steps-truncated",
        true,
        vec![
            vec![
                opens(r#"{"steps":[{"tool":"type","text":"a"}"#),
                Part::AfterCalls(1),
                ends(r#",{"tool":"ke"#, "length"),
            ],
            says("done"),
        ],
    )
    .await;
    stage.run("type a", "early").await.unwrap();
    assert_eq!(stage.calls().len(), 1);
    let (_, told) = stage.told(1);
    assert!(
        told.contains("output limit") && told.contains("1. type: Done."),
        "{told}"
    );
    assert_eq!(stage.of("tool_result")[0]["outcome"], "error");
}

#[tokio::test]
async fn arguments_that_are_no_valid_call_in_the_end_run_nothing_more() {
    let stage = Stage::new(
        "early-steps-invalid",
        true,
        vec![
            vec![
                opens(r#"{"steps":[{"tool":"type","text":"a"}"#),
                Part::AfterCalls(1),
                ends(r#",{"tool":"fly"}]}"#, "tool_calls"),
            ],
            says("done"),
        ],
    )
    .await;
    stage.run("type a", "early").await.unwrap();
    assert_eq!(stage.calls().len(), 1);
    let (_, told) = stage.told(1);
    assert!(
        told.contains("did not come out") && told.contains("1. type: Done."),
        "{told}"
    );
}

#[tokio::test]
async fn a_step_that_is_never_answered_has_an_unknown_outcome() {
    let stage = Stage::new(
        "early-steps-lost",
        true,
        vec![
            vec![
                opens(r#"{"steps":[{"tool":"type","text":"die"}"#),
                Part::AfterCalls(1),
                ends(r#",{"tool":"key","key":"enter"}]}"#, "tool_calls"),
            ],
            says("done"),
        ],
    )
    .await;
    stage.run("type", "early").await.unwrap();
    assert_eq!(stage.calls().len(), 1);
    assert_eq!(stage.of("mcp_uncertain").len(), 1);
    assert_eq!(stage.of("tool_result")[0]["outcome"], "unknown");
    let told = stage.sent(1);
    assert!(
        told.contains("1. type has an unknown outcome") && told.contains("were not run"),
        "{told}"
    );
}

#[tokio::test]
async fn with_a_card_to_answer_nothing_runs_before_the_answer() {
    let stage = Stage::new(
        "early-steps-card",
        false,
        vec![
            vec![
                opens(r#"{"steps":[{"tool":"type","text":"a"}"#),
                Part::Pause(Duration::from_millis(500)),
                ends("]}", "tool_calls"),
            ],
            says("done"),
        ],
    )
    .await;
    let native = stage.rig.services.native.clone();
    let request = turn(stage.session, &stage.cwd, "type a");
    let running = tokio::spawn(async move { native.execute(request, "early").await });
    let permission = wait_event(&stage.rig, "permission_requested").await;
    assert!(stage.calls().is_empty());
    answer(&stage.rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(
        stage.calls(),
        [json!({"steps":[{"tool":"type","text":"a"}]})]
    );
    assert!(stage.of("early_step").is_empty());
}

#[tokio::test]
async fn a_hook_that_may_refuse_the_call_sees_it_before_anything_runs() {
    let stage = Stage::new(
        "early-steps-hook",
        true,
        vec![
            vec![
                opens(r#"{"steps":[{"tool":"type","text":"a"}"#),
                Part::Pause(Duration::from_millis(500)),
                ends("]}", "tool_calls"),
            ],
            says("done"),
        ],
    )
    .await;
    let refuse = if cfg!(windows) {
        "[Console]::Error.WriteLine('not now'); exit 2"
    } else {
        "echo 'not now' >&2; exit 2"
    };
    std::fs::write(
        stage.rig.paths.data_dir().join("native-hooks.json"),
        json!({"hooks":{"PreToolUse":[{"matcher":"^mcp__.+__run_steps$","hooks":[{"type":"command","command":refuse}]}]}})
            .to_string(),
    )
    .unwrap();
    stage.rig.services.native.hooks.enable_as_shown().unwrap();
    stage.run("type a", "early").await.unwrap();
    assert!(stage.calls().is_empty());
    let (_, told) = stage.told(1);
    assert!(told.contains("not now"), "{told}");
}

#[tokio::test]
async fn a_stopped_turn_leaves_what_ran_to_the_next_one() {
    let stage = Stage::new(
        "early-steps-stopped",
        true,
        vec![
            vec![
                opens(r#"{"steps":[{"tool":"type","text":"a"}"#),
                Part::AfterCalls(1),
                Part::Hold,
            ],
            says("done"),
        ],
    )
    .await;
    let native = stage.rig.services.native.clone();
    let request = turn(stage.session, &stage.cwd, "type a");
    let running = tokio::spawn(async move { native.execute(request, "early").await });
    tokio::time::timeout(Duration::from_secs(60), async {
        while !events(&stage.rig).iter().any(|record| {
            record["event"]["type"] == "early_step" && record["event"]["phase"] == "finished"
        }) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    stage.rig.services.native.stop(stage.session);
    let _ = running.await.unwrap();
    stage.run("go on", "later").await.unwrap();
    assert_eq!(stage.calls().len(), 1);
    let (call, told) = stage.told(1);
    assert_eq!(call["steps"], json!([{"tool":"type","text":"a"}]));
    assert!(
        told.contains("stopped") && told.contains("1. type: Done."),
        "{told}"
    );
}

#[tokio::test]
async fn an_app_that_ended_in_between_tells_the_next_turn_what_ran() {
    for answered in [true, false] {
        let stage = Stage::new(
            if answered {
                "early-steps-crash"
            } else {
                "early-steps-crash-unanswered"
            },
            true,
            vec![
                vec![
                    opens(r#"{"steps":[{"tool":"type","text":"a"}"#),
                    Part::AfterCalls(1),
                    ends("]}", "tool_calls"),
                ],
                says("done"),
                says("again"),
            ],
        )
        .await;
        stage.run("type a", "early").await.unwrap();
        // The journal as it was when the app went away: after the step was sent, or answered.
        let journal = stage
            .rig
            .services
            .native
            .store
            .directory(&stage.cwd, stage.session)
            .unwrap()
            .join("journal.jsonl");
        let phase = if answered { "finished" } else { "started" };
        let text = std::fs::read_to_string(&journal).unwrap();
        let mut kept = String::new();
        for line in text.lines() {
            kept.push_str(line);
            kept.push('\n');
            let event = &serde_json::from_str::<Value>(line).unwrap()["event"];
            if event["type"] == "early_step" && event["phase"] == phase {
                break;
            }
        }
        std::fs::write(&journal, kept).unwrap();
        let runtime = reload(&stage.rig);
        *super::super::lock(&runtime.mcp.computer_use_fixture) = Some(fixture(stage.helper.path()));
        runtime
            .execute(turn(stage.session, &stage.cwd, "go on"), "later")
            .await
            .unwrap();
        assert!(stage.calls().is_empty(), "nothing is sent again");
        if answered {
            assert_eq!(
                stage.told(2).0["steps"],
                json!([{"tool":"type","text":"a"}])
            );
        }
        let told = stage.sent(2);
        assert!(told.contains("The app ended"), "{told}");
        assert_eq!(told.contains("1. type: Done."), answered, "{told}");
        assert_eq!(
            told.contains("1. type has an unknown outcome"),
            !answered,
            "{told}"
        );
    }
}

#[tokio::test]
async fn screen_steps_are_asked_for_at_low_effort_from_the_third_reply_on() {
    for on in [true, false] {
        let session = if on { "low-effort" } else { "low-effort-off" };
        let screen = || {
            vec![
                opens(r#"{"steps":[{"tool":"key","key":"enter"}"#),
                ends("]}", "tool_calls"),
            ]
        };
        let other = vec![
            frame(
                json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"list","type":"function","function":{"name":"list_files","arguments":"{}"}}]},"finish_reason":"tool_calls"}]}),
            ),
            Part::Send("data: [DONE]\n\n".into()),
        ];
        let stage = Stage::new(
            session,
            true,
            vec![screen(), screen(), screen(), other, says("done")],
        )
        .await;
        stage
            .rig
            .services
            .native
            .config
            .update(&json!({"reasoningEffort":"high"}))
            .unwrap();
        std::fs::write(
            stage.rig.paths.settings_file(),
            format!("export default {{\"computerUse\":true,\"computerUseLowEffort\":{on}}};\n"),
        )
        .unwrap();
        stage.run("press enter", "effort").await.unwrap();
        let requests = stage.gateway.requests.lock().unwrap();
        let efforts: Vec<_> = requests
            .iter()
            .map(|request| request["reasoning_effort"].as_str().unwrap())
            .collect();
        let eased = if on { "low" } else { "high" };
        assert_eq!(efforts, ["high", "high", eased, eased, "high"]);
    }
}
