//! Reading the consecutive read-only calls of one reply at the same time.
//!
//! The prompt asks the model to send independent calls together, and the loop used to run them one
//! after another. A run of calls that only read files (`READS`) is now read together when the loop
//! reaches its first call; the loop then goes through the calls one by one as before and finds the
//! later results ready. Nothing else about a call changes: its `tool_call` and `tool_result` are
//! recorded in the order the model sent them, its limits and hooks are checked in its own turn, and
//! a result that was read ahead and is not wanted after all is dropped.
//!
//! What keeps this the same as reading one by one:
//!
//! - Only a run of read calls with nothing else between them. A read that follows an edit, a
//!   command or any other tool in the same reply is read after that tool, as before.
//! - Only tools no `PreToolUse` or `PostToolUse` hook of the user matches. A hook may refuse a read
//!   before it happens, and a hook that runs after one read may change what the next one sees.
//! - A call that needs the user (a file named like a secret shows a card) ends the run: nothing
//!   after it is kept, because the files may change while the card waits.
//! - A result is used only for the call it was read for, with the same arguments.
use super::tools::{PreparedTool, ToolContext, ToolExecutor};
use serde_json::Value;
use std::collections::HashMap;

/// The tools whose whole result is one read (`ToolExecutor::prepare`): of files on a blocking
/// thread, and for `search_code` of the project's index. The Git reads start a process each and
/// stay one at a time.
const READS: [&str; 8] = [
    "list_files",
    "read_file",
    "search_files",
    "search_code",
    "list_symbols",
    "find_definitions",
    "find_references",
    "map_project",
];

/// How many calls are read together. A search already uses up to eight threads of its own.
const AT_ONCE: usize = 8;

/// A later call of the run: what the loop will find when it reaches it.
pub(super) struct Ahead {
    id: String,
    name: String,
    args: Value,
}

/// The arguments of a call as the loop reads them: one JSON object, also when it was sent as a JSON
/// string. Anything else is the model's mistake, which the loop tells it in the call's own turn.
fn object_arguments(raw: &str) -> Option<Value> {
    let args = match serde_json::from_str::<Value>(raw).ok()? {
        Value::String(text) => serde_json::from_str::<Value>(&text).ok()?,
        other => other,
    };
    args.is_object().then_some(args)
}

/// The read calls that follow `calls[index]` with nothing else between them, when that call is a
/// read itself. `available` says whether a tool is in this request's tools and free of hooks.
pub(super) fn following(
    calls: &[Value],
    index: usize,
    available: impl Fn(&str) -> bool,
) -> Vec<Ahead> {
    let readable = |name: &str| READS.contains(&name) && available(name);
    let first = calls
        .get(index)
        .and_then(|call| call["function"]["name"].as_str());
    if !first.is_some_and(readable) {
        return Vec::new();
    }
    calls[index + 1..]
        .iter()
        .map_while(|call| {
            let id = call["id"].as_str()?;
            let name = call["function"]["name"]
                .as_str()
                .filter(|name| readable(name))?;
            let args = object_arguments(call["function"]["arguments"].as_str().unwrap_or(""))?;
            Some(Ahead {
                id: id.to_owned(),
                name: name.to_owned(),
                args,
            })
        })
        .take(AT_ONCE - 1)
        .collect()
}

/// The results read ahead for the calls of one reply.
#[derive(Default)]
pub(super) struct ReadBatch {
    /// By call id: the arguments it was read with, and the result.
    ready: HashMap<String, (Value, Value)>,
}

impl ReadBatch {
    /// The result read ahead for this call, when it was read with these arguments.
    pub(super) fn take(&mut self, id: &str, args: &Value) -> Option<Value> {
        let (read_with, value) = self.ready.remove(id)?;
        (read_with == *args).then_some(value)
    }

    /// Prepare this call and read the calls that follow it at the same time. The answer is this
    /// call's own, exactly as `prepare` gives it; the later results wait for their calls.
    pub(super) async fn read(
        &mut self,
        executor: &ToolExecutor,
        context: &ToolContext,
        name: &str,
        args: &Value,
        following: Vec<Ahead>,
    ) -> Result<PreparedTool, String> {
        let contexts: Vec<ToolContext> = following
            .iter()
            .map(|ahead| {
                let mut context = context.clone();
                context.tool_call_id = ahead.id.clone();
                context
            })
            .collect();
        let ahead = futures_util::future::join_all(
            following
                .iter()
                .zip(&contexts)
                .map(|(ahead, context)| executor.prepare(context, &ahead.name, &ahead.args)),
        );
        let (first, rest) = tokio::join!(executor.prepare(context, name, args), ahead);
        // A first call that waits for the user leaves nothing behind it either.
        if !matches!(first, Ok(PreparedTool::ReadOnly(_))) {
            return first;
        }
        for (call, result) in following.into_iter().zip(rest) {
            // An error is found again in the call's own turn; a card ends the run.
            let Ok(PreparedTool::ReadOnly(value)) = result else {
                break;
            };
            self.ready.insert(call.id, (call.args, value));
        }
        first
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(id: &str, name: &str, arguments: &str) -> Value {
        json!({"id":id,"type":"function","function":{"name":name,"arguments":arguments}})
    }

    fn ids(ahead: &[Ahead]) -> Vec<&str> {
        ahead.iter().map(|call| call.id.as_str()).collect()
    }

    #[test]
    fn a_run_of_reads_ends_at_the_first_call_that_is_not_one() {
        let calls = [
            call("a", "read_file", r#"{"path":"a.txt"}"#),
            call("b", "search_files", r#"{"query":"x"}"#),
            call("c", "list_files", "{}"),
            call("d", "edit_file", r#"{"path":"a.txt"}"#),
            call("e", "read_file", r#"{"path":"a.txt"}"#),
        ];
        assert_eq!(ids(&following(&calls, 0, |_| true)), ["b", "c"]);
        assert_eq!(ids(&following(&calls, 1, |_| true)), ["c"]);
        // The last read of the run has nothing to read ahead, and neither has a call that is no read.
        assert!(following(&calls, 2, |_| true).is_empty());
        assert!(following(&calls, 3, |_| true).is_empty());
        assert!(following(&calls, 4, |_| true).is_empty());
    }

    #[test]
    fn git_reads_commands_and_mcp_tools_are_never_read_ahead() {
        for name in [
            "git_status",
            "git_diff",
            "run_command",
            "web_fetch",
            "mcp_abc",
        ] {
            let calls = [call("a", "read_file", "{}"), call("b", name, "{}")];
            assert!(following(&calls, 0, |_| true).is_empty(), "{name}");
            let calls = [call("a", name, "{}"), call("b", "read_file", "{}")];
            assert!(following(&calls, 0, |_| true).is_empty(), "{name}");
        }
    }

    #[test]
    fn a_tool_with_a_hook_or_outside_the_request_is_read_in_its_own_turn() {
        let calls = [
            call("a", "read_file", "{}"),
            call("b", "search_files", "{}"),
            call("c", "read_file", "{}"),
        ];
        // The run stops before the tool that is not free.
        assert_eq!(
            ids(&following(&calls, 0, |name| name != "search_files")),
            [] as [&str; 0]
        );
        // A first call that is not free starts no run at all.
        assert!(following(&calls, 0, |name| name != "read_file").is_empty());
    }

    #[test]
    fn arguments_the_loop_would_refuse_end_the_run() {
        let calls = [
            call("a", "read_file", "{}"),
            call("b", "read_file", r#"{"path":"b.txt"}"#),
            call("c", "read_file", r#"{"path":"c"#),
            call("d", "read_file", "{}"),
        ];
        assert_eq!(ids(&following(&calls, 0, |_| true)), ["b"]);
        for bad in ["null", "[1]", "7", r#""text""#] {
            let calls = [call("a", "read_file", "{}"), call("b", "read_file", bad)];
            assert!(following(&calls, 0, |_| true).is_empty(), "{bad}");
        }
        // An object sent as a JSON string is read as the object, as the loop does.
        let calls = [
            call("a", "read_file", "{}"),
            call("b", "read_file", r#""{\"path\":\"b.txt\"}""#),
        ];
        let ahead = following(&calls, 0, |_| true);
        assert_eq!(ahead[0].args, json!({"path":"b.txt"}));
    }

    #[test]
    fn no_more_than_eight_calls_are_read_together() {
        let calls: Vec<Value> = (0..20)
            .map(|index| call(&index.to_string(), "read_file", "{}"))
            .collect();
        assert_eq!(following(&calls, 0, |_| true).len(), AT_ONCE - 1);
    }

    #[test]
    fn a_result_is_given_only_to_its_call_with_the_arguments_it_was_read_with() {
        let mut batch = ReadBatch::default();
        batch.ready.insert(
            "b".into(),
            (json!({"path":"b.txt"}), json!({"content":"B"})),
        );
        assert_eq!(batch.take("c", &json!({"path":"b.txt"})), None);
        assert_eq!(batch.take("b", &json!({"path":"other.txt"})), None);
        // A refused take drops the result: it is read again rather than kept for later.
        assert_eq!(batch.take("b", &json!({"path":"b.txt"})), None);
        batch.ready.insert(
            "b".into(),
            (json!({"path":"b.txt"}), json!({"content":"B"})),
        );
        assert_eq!(
            batch.take("b", &json!({"path":"b.txt"})),
            Some(json!({"content":"B"}))
        );
    }
}
