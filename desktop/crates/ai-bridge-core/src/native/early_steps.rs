//! Screen steps that run while the model is still writing the rest of them.
//!
//! A reply that works the screen is mostly one `run_steps` call of the app's own computer-use server,
//! and the model writes its list step by step. The first step is known long before the reply ends, so
//! it is sent as soon as it is whole, and so is each one after it. When the reply has ended, the call
//! itself runs only what is left and takes the look at the end, and its result reads as if the whole
//! list had run in one call.
//!
//! It is done only where the finished call would start without asking: the computer is handed over (or
//! approvals are off), no hook of the user's may refuse the call, and the reply starts with it.
//! Anywhere else the call waits for the end of the reply and for its card, as every other call does.
//!
//! A step that was sent cannot be taken back. Each is on record before the server hears of it
//! (`early_step`), and a reply that breaks off after one ran is not simply asked for again: the steps
//! that ran go into the history as a call of their own with its result, and the model goes on from
//! there. An app that ended in between does the same at the next turn of the chat ([`unsettled`]).
use super::{hooks, lock, mcp, provider, store, NativeRuntime, Run};
use crate::voice_control::steps::StepStream;
use serde_json::{json, Value};
use std::sync::Mutex;
use tokio::sync::mpsc::UnboundedSender;

/// The computer-use tool that takes a list of steps.
const RUN_STEPS: &str = "run_steps";
/// The most steps its list may have.
pub(super) const MAX_STEPS: usize = 20;
/// Why the rest of a reply's steps did not run.
pub(super) const BROKE_OFF: &str = "The reply broke off before it ended, so this call holds only the steps that had already run while it was being written. Nothing after them ran.";
pub(super) const CUT_OFF: &str = "The reply was cut off by its output limit, so the steps after these were not run. Send the rest in a new call.";
pub(super) const STOPPED: &str = "The turn was stopped before the reply ended, so this call holds only the steps that had already run while it was being written. Nothing after them ran.";
pub(super) const UNREADABLE: &str = "The arguments of this call did not come out as a valid list that starts with these steps, so nothing else of it was run.";
pub(super) const UNANSWERED: &str =
    "A step of this call was sent and never answered, so the steps after it were not run.";
const APP_ENDED: &str = "The app ended before the reply did, so this call holds only the steps that had already run while it was being written. Nothing after them ran.";

/// Takes the steps of a reply's first tool call out of its frames, each as soon as it is whole.
pub(super) struct Reader {
    /// The model's name for `run_steps`, until the reply turns out to hold something else.
    tool: Option<String>,
    /// The call's place in the reply, once it began.
    call: Option<Option<u64>>,
    stream: StepStream,
    steps: UnboundedSender<Value>,
}
impl Reader {
    pub(super) fn new(tool: Option<&str>, steps: UnboundedSender<Value>) -> Self {
        Self {
            tool: tool.map(str::to_owned),
            call: None,
            stream: StepStream::default(),
            steps,
        }
    }
    /// The steps one frame of the reply completed.
    pub(super) fn read(
        &mut self,
        profile: &super::config::Profile,
        frame: Option<&Value>,
    ) -> Vec<Value> {
        let (Some(tool), Some(frame)) = (self.tool.clone(), frame) else {
            return Vec::new();
        };
        let mut steps = Vec::new();
        for piece in provider::tool_pieces(profile, frame) {
            let named = piece.name.as_deref().map(|name| name == tool);
            let same = match self.call {
                // Only the first call of a reply: what stands before it would have to run first.
                None => {
                    self.call = Some(piece.index);
                    named == Some(true)
                }
                Some(call) => {
                    named != Some(false) && (piece.index.is_none() || piece.index == call)
                }
            };
            if !same {
                self.tool = None;
                break;
            }
            steps.extend(self.stream.push(&piece.arguments));
        }
        steps
    }
    /// Hands steps over, after the frame they came in is on record.
    pub(super) fn send(&self, steps: Vec<Value>) {
        for step in steps {
            // Nobody takes them any more once a step failed.
            let _ = self.steps.send(step);
        }
    }
}

/// What ran of a call before the reply that holds it had ended.
#[derive(Debug, Default)]
pub(in crate::native) struct EarlySteps {
    /// Names these steps on record, until the reply has a call to put them under.
    pub(super) id: String,
    /// The model's name for the tool.
    pub(super) tool: String,
    pub(super) steps: Vec<Value>,
    /// What the server said of each step it answered.
    pub(super) lines: Vec<String>,
    /// The last of them failed, so the rest of the list is not run.
    pub(super) failed: bool,
    /// The last of them was sent and never answered.
    pub(super) lost: Option<String>,
}
impl EarlySteps {
    pub(super) fn new(tool: &str) -> Self {
        Self {
            id: format!("early_{}", uuid::Uuid::new_v4()),
            tool: tool.to_owned(),
            ..Self::default()
        }
    }
    pub(in crate::native) fn any(&self) -> bool {
        !self.steps.is_empty()
    }
    /// Takes the server's answer to the last step sent.
    pub(super) fn answered(&mut self, raw: &Value) -> &str {
        let result = &raw["result"];
        let text = result["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let number = self.steps.len();
        let tool = self.steps[number - 1]["tool"].as_str().unwrap_or("");
        self.failed = raw.get("error").is_some()
            || result["isError"] == true
            || text.starts_with(&format!("{number}. {tool} failed: "));
        self.lines.push(if text.is_empty() {
            format!(
                "{number}. {tool} failed: the computer-use server gave no answer that can be read"
            )
        } else {
            text
        });
        &self.lines[number - 1]
    }
    /// Whether the finished call starts with exactly the steps that ran.
    pub(super) fn fits(&self, args: &Value) -> bool {
        args["steps"]
            .as_array()
            .is_some_and(|steps| steps.starts_with(&self.steps))
    }
    /// The finished call without what ran: the steps left, or only the look when there are none or
    /// one failed. `ran` is the server's own argument, outside its schema.
    pub(in crate::native) fn rest(&self, args: &Value) -> Value {
        let mut rest = args.clone();
        rest["ran"] = json!(self.steps.len());
        rest["steps"] = if self.failed {
            json!([])
        } else {
            json!(args["steps"]
                .as_array()
                .and_then(|steps| steps.get(self.steps.len()..))
                .unwrap_or_default())
        };
        rest
    }
    /// Puts what the steps said in front of what the rest of the call answered.
    pub(in crate::native) fn join(&self, args: &Value, raw: &mut Value) {
        let mut lines = self.lines.clone();
        let left = args["steps"].as_array().map_or(0, Vec::len) - self.steps.len();
        if self.failed && left > 0 {
            lines.push(format!("The {left} steps after it were not run."));
        }
        let Some(content) = raw["result"]["content"].as_array_mut() else {
            return;
        };
        let said = content.iter_mut().rev().find(|part| part["type"] == "text");
        match said {
            Some(part) => {
                if let Some(text) = part["text"].as_str().filter(|text| !text.is_empty()) {
                    lines.push(text.to_owned());
                }
                part["text"] = json!(lines.join("\n"));
            }
            None => content.push(json!({"type":"text","text":lines.join("\n")})),
        }
    }
    /// The content of a result for a call that did not go past these steps.
    pub(in crate::native) fn only(&self, why: &str) -> Value {
        let mut lines = self.lines.clone();
        if let (Some(lost), Some(step)) = (&self.lost, self.steps.last()) {
            lines.push(format!(
                "{}. {} has an unknown outcome: {lost}",
                self.steps.len(),
                step["tool"].as_str().unwrap_or("The step"),
            ));
        }
        json!({"error":format!("{why}\nWhat ran:\n{}\nLook at the screen before you go on, and do not repeat these steps.", lines.join("\n"))})
    }
}

/// Early steps of a run whose reply never reached the journal: the app ended in between.
pub(super) fn unsettled(journal: &store::Journal, run: &str) -> Option<EarlySteps> {
    let mut early: Option<EarlySteps> = None;
    for record in journal.of_kinds(&["early_step", "provider_message"]) {
        if record["runId"] != run {
            continue;
        }
        let event = &record["event"];
        // The reply's own call, or the one made for the steps, has them from here on.
        if event["type"] == "provider_message" {
            early = None;
            continue;
        }
        let id = event["toolCallId"].as_str().unwrap_or("");
        let steps = early
            .take()
            .filter(|early| early.id == id)
            .unwrap_or_else(|| EarlySteps {
                id: id.to_owned(),
                tool: event["name"].as_str().unwrap_or("").to_owned(),
                ..EarlySteps::default()
            });
        let steps = early.insert(steps);
        match event["phase"].as_str() {
            Some("started") => {
                steps.steps.push(event["step"].clone());
                steps.lost = Some("the app ended before it was answered".into());
            }
            Some("finished") => {
                steps.lost = None;
                steps.answered(&event["raw"]);
            }
            Some("not_run") => {
                steps.steps.pop();
                steps.lost = None;
            }
            // Its reason is on the record.
            _ => steps.lost = event["reason"].as_str().map(str::to_owned),
        }
    }
    early.filter(EarlySteps::any)
}

impl NativeRuntime {
    /// The model's name for `run_steps` when a call of it in the next reply may start early.
    pub(super) fn early_tool(
        &self,
        run: &Run,
        snapshot: &mcp::ToolsetSnapshot,
        hookset: &hooks::TurnHooks,
    ) -> Option<String> {
        // Delegated work has its own order of effects; it keeps to finished calls.
        if run.child.is_some() || run.group().is_some() || !self.steps_need_no_card(run) {
            return None;
        }
        let (name, route) = snapshot.routes.iter().find(|(_, route)| {
            mcp::computer_use::owned(&route.server) && route.original == RUN_STEPS
        })?;
        let offered = snapshot
            .definitions
            .iter()
            .any(|definition| definition["function"]["name"] == *name);
        // A hook reads the whole call, which is not there yet.
        let hooked = !hookset
            .groups("PreToolUse", Some(&route.hook_name()))
            .is_empty();
        (offered && !hooked).then(|| name.clone())
    }
    /// Read before every step, so a switch turned off or a move to plan mode holds from the next one.
    pub(in crate::native) fn steps_need_no_card(&self, run: &Run) -> bool {
        !run.plan_mode() && (run.bypass() || self.mcp.computer_use_handed_over())
    }

    /// The result of a call that did not go past the steps that ran early.
    pub(super) fn early_result(
        &self,
        journal: &Mutex<store::Journal>,
        run: &str,
        id: &str,
        early: &EarlySteps,
        why: &str,
    ) -> Result<(), String> {
        let content = early.only(why);
        let identity = json!({"serverId":mcp::computer_use::SERVER_ID,"serverName":mcp::computer_use::NAME,"originalToolName":RUN_STEPS,"configRevision":"","earlySteps":early.steps.len()});
        if early.lost.is_some() {
            self.emit(
                journal,
                run,
                json!({"type":"mcp_uncertain","toolCallId":id,"serverId":identity["serverId"],"serverName":identity["serverName"],"originalToolName":RUN_STEPS,"configRevision":"","message":content["error"]}),
                None,
            )?;
        }
        let outcome = if early.lost.is_some() {
            "unknown"
        } else {
            "error"
        };
        self.emit(
            journal,
            run,
            json!({"type":"tool_result","toolCallId":id,"name":early.tool,"content":content,"isError":true,"outcome":outcome,"mcp":identity}),
            None,
        )
    }

    /// Puts steps whose reply holds no call for them into the history as a call of their own, so the
    /// next request says what was done to the screen.
    pub(super) fn settle_early(
        &self,
        journal: &Mutex<store::Journal>,
        run: &str,
        early: &EarlySteps,
        why: &str,
    ) -> Result<(), String> {
        if !early.any() {
            return Ok(());
        }
        let arguments = json!({"steps":early.steps,"then":"nothing"});
        let message = json!({"role":"assistant","content":"","tool_calls":[{"id":early.id,"type":"function","function":{"name":early.tool,"arguments":arguments.to_string()}}]});
        self.emit(
            journal,
            run,
            json!({"type":"provider_message","message":message,"early":true}),
            None,
        )?;
        self.emit(
            journal,
            run,
            json!({"type":"tool_call","toolCallId":early.id,"name":early.tool,"arguments":arguments}),
            None,
        )?;
        self.early_result(journal, run, &early.id, early, why)
    }

    /// The same for a run the app ended in the middle of.
    pub(super) fn settle_interrupted(
        &self,
        journal: &Mutex<store::Journal>,
        run: &str,
    ) -> Result<(), String> {
        let early = unsettled(&lock(journal), run);
        match early {
            Some(early) => self.settle_early(journal, run, &early, APP_ENDED),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(protocol: &str) -> super::super::config::Profile {
        super::super::config::Profile {
            id: "p".into(),
            public: json!({"protocol":protocol,"model":"m"}),
            api_key: String::new(),
            simulation: None,
            oauth: None,
        }
    }
    fn reader(tool: &str) -> Reader {
        Reader::new(Some(tool), tokio::sync::mpsc::unbounded_channel().0)
    }
    fn chat(calls: Value) -> Value {
        json!({"raw":{"choices":[{"index":0,"delta":{"tool_calls":calls}}]}})
    }

    #[test]
    fn the_first_call_gives_its_steps_as_they_come_and_any_other_reply_gives_none() {
        let openai = profile("openai_chat_completions");
        let mut steps = reader("run");
        let first = chat(
            json!([{"index":0,"id":"a","function":{"name":"run","arguments":"{\"steps\":[{\"tool\":\"type\",\"text\":\"x\"}"}}]),
        );
        assert_eq!(steps.read(&openai, Some(&first)).len(), 1);
        let more = chat(json!([{"index":0,"function":{"arguments":",{\"tool\":\"key\"}]}"}}]));
        assert_eq!(
            steps.read(&openai, Some(&more)),
            vec![json!({"tool":"key"})]
        );
        // Another call begins: this one is over.
        let next = chat(
            json!([{"index":1,"id":"b","function":{"name":"run","arguments":"{\"steps\":[{\"tool\":\"key\"}]}"}}]),
        );
        assert!(steps.read(&openai, Some(&next)).is_empty());

        // A call before it has to run first.
        let mut steps = reader("run");
        let other = chat(
            json!([{"index":0,"id":"a","function":{"name":"read_file","arguments":"{}"}},{"index":1,"id":"b","function":{"name":"run","arguments":"{\"steps\":[{\"tool\":\"key\"}]}"}}]),
        );
        assert!(steps.read(&openai, Some(&other)).is_empty());
        assert!(steps.read(&openai, Some(&next)).is_empty());

        let anthropic = profile("anthropic_messages");
        let mut steps = reader("run");
        for (frame, count) in [
            (
                json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":"On it"}}),
                0,
            ),
            (
                json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"a","name":"run","input":{}}}),
                0,
            ),
            (
                json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"steps\":[{\"tool\":\"key\"}"}}),
                1,
            ),
        ] {
            assert_eq!(
                steps.read(&anthropic, Some(&json!({"raw":frame}))).len(),
                count
            );
        }
        // Nothing may start early: nothing is read.
        let mut none = Reader::new(None, tokio::sync::mpsc::unbounded_channel().0);
        assert!(none.read(&openai, Some(&first)).is_empty());
    }

    fn said(text: &str) -> Value {
        json!({"result":{"content":[{"type":"text","text":text}]}})
    }

    #[test]
    fn the_parts_of_a_call_read_like_the_whole_of_it() {
        let args = json!({"steps":[{"tool":"type","text":"a"},{"tool":"key"},{"tool":"wait"}],"then":"snapshot"});
        let mut early = EarlySteps::new("run");
        early.steps.push(json!({"tool":"type","text":"a"}));
        assert_eq!(early.answered(&said("1. type: Typed.")), "1. type: Typed.");
        assert!(early.fits(&args) && !early.failed);
        assert!(!early.fits(&json!({"steps":[{"tool":"type","text":"b"}]})));
        assert!(!early.fits(&json!({"steps":[]})));
        assert_eq!(
            early.rest(&args),
            json!({"steps":[{"tool":"key"},{"tool":"wait"}],"then":"snapshot","ran":1})
        );
        let mut raw = json!({"result":{"content":[{"type":"image"},{"type":"text","text":"2. key: Pressed.\n3. wait: Waited."}]}});
        early.join(&args, &mut raw);
        assert_eq!(
            raw["result"]["content"][1]["text"],
            "1. type: Typed.\n2. key: Pressed.\n3. wait: Waited."
        );

        early.steps.push(json!({"tool":"key"}));
        early.answered(&said("2. key failed: no such key"));
        assert!(early.failed);
        assert_eq!(
            early.rest(&args),
            json!({"steps":[],"then":"snapshot","ran":2})
        );
        let mut raw =
            json!({"result":{"content":[{"type":"text","text":"tree"},{"type":"text","text":""}]}});
        early.join(&args, &mut raw);
        assert_eq!(raw["result"]["content"][0]["text"], "tree");
        assert_eq!(
            raw["result"]["content"][1]["text"],
            "1. type: Typed.\n2. key failed: no such key\nThe 1 steps after it were not run."
        );
    }
}
