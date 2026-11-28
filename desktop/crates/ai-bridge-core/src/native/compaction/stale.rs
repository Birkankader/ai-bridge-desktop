//! Tool results that went stale, left out of a chat turn's view.
//!
//! A long turn reads the same file again after editing it, runs the same tests again, asks for the
//! same diff again. Every earlier copy stays in the history and is sent with every request until a
//! summary replaces it, so a turn carries ever more text it should no longer believe. Two kinds of
//! result are out of date by what came after them:
//!
//! - one whose call, the same tool with the same arguments, was made again later and answered;
//! - a `read_file` of a file that `write_file`, `edit_file` or `apply_patch` wrote after the read.
//!
//! Such a result is sent as a short note that says why it is not there. A note changes the history
//! from its place on, and the provider's cache with it, so results are not left out one at a time:
//! the stale ones wait until they are a good part of what the results take (at least 64 KiB and a
//! fifth of the results' text), and then all go together. Between two such steps the history only
//! grows. Results under 1 KiB, results with screenshots and errors are never left out, and nothing
//! is guessed about files a command changed.
//!
//! This is the chat turn's view only. The journal keeps every byte, the transcript shows every
//! result, and the view a summary is hashed from is not touched. What is left out depends only on
//! the records, in their order, so every request of a turn, and the summary request that reads the
//! same history, sends the same bytes.
use crate::native::tools::read_first::{path_key, written};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// A result shorter than this costs less than the note that would replace it.
const MIN_BYTES: usize = 1024;
/// Stale results are left out together once they hold this much text...
const FLUSH_BYTES: usize = 64 * 1024;
/// ...and at least this share of the text the results send, so a step that changes the history
/// frees a good part of it.
const FLUSH_SHARE: usize = 5;

enum Reason {
    CalledAgain(String),
    Written(String),
}

impl Reason {
    fn note(&self) -> String {
        match self {
            Reason::CalledAgain(name) => format!(
                "[Left out to keep the context small: the same {name} call, with the same arguments, was made again later and its newer result is further down. Call it again if you need it.]"
            ),
            Reason::Written(path) => format!(
                "[Left out to keep the context small: {path} was written after this read, so this text is out of date. Read the file again for its current text.]"
            ),
        }
    }
}

/// The text a chat turn sends for each tool result of `records` (the view after a summary's cut, in
/// order, the withdrawn runs left out), by the result's `seq`: what the model reads of it, or the
/// note in its place. A result a `PostToolUse` hook replaced (`tool_output_replaced`, such as
/// Context Mode's index of a large output) is sent as the hook's text.
pub(super) fn texts<'a>(records: impl IntoIterator<Item = &'a Value>) -> HashMap<u64, String> {
    let mut calls: HashMap<&str, (&str, &Value)> = HashMap::new();
    let mut texts: HashMap<u64, String> = HashMap::new();
    // The newest result of each call, which a hook's replacement is for.
    let mut results: HashMap<&str, u64> = HashMap::new();
    // The newest answered result of each call, and the reads of each file since it was last written.
    let mut latest: HashMap<(&str, String), u64> = HashMap::new();
    let mut reads: HashMap<String, Vec<u64>> = HashMap::new();
    let mut stale: HashSet<u64> = HashSet::new();
    let mut pending: Vec<(u64, Reason)> = vec![];
    let (mut pending_bytes, mut sent_bytes) = (0usize, 0usize);
    for record in records {
        let event = &record["event"];
        match event["type"].as_str() {
            Some("provider_message") => {
                for call in event["message"]["tool_calls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    if let (Some(id), Some(name)) =
                        (call["id"].as_str(), call["function"]["name"].as_str())
                    {
                        calls.insert(id, (name, &call["function"]["arguments"]));
                    }
                }
            }
            Some("tool_result") => {
                let Some(seq) = record["seq"].as_u64() else {
                    continue;
                };
                let content = &event["content"];
                let text = crate::native::tools::tool_text(content);
                sent_bytes += text.len();
                texts.insert(seq, text);
                if let Some(id) = event["toolCallId"].as_str() {
                    results.insert(id, seq);
                }
                // A failed call answered nothing newer, and a result with screenshots stays as it
                // is: its pictures follow it.
                let failed = event["isError"] == true || content.get("error").is_some();
                let pictured = content["images"].as_array().is_some_and(|i| !i.is_empty());
                let Some(&(name, arguments)) =
                    event["toolCallId"].as_str().and_then(|id| calls.get(id))
                else {
                    continue;
                };
                if failed || pictured {
                    continue;
                }
                let mut superseded = vec![];
                let key = (name, crate::native::repeat_guard::arguments(arguments));
                if let Some(earlier) = latest.insert(key, seq) {
                    superseded.push((earlier, Reason::CalledAgain(name.to_owned())));
                }
                for path in written(name, content) {
                    for earlier in reads.remove(&path_key(path)).unwrap_or_default() {
                        superseded.push((earlier, Reason::Written(path.to_owned())));
                    }
                }
                if name == "read_file" {
                    if let Some(path) = content["path"].as_str() {
                        reads.entry(path_key(path)).or_default().push(seq);
                    }
                }
                for (earlier, reason) in superseded {
                    let bytes = texts.get(&earlier).map_or(0, String::len);
                    if bytes >= MIN_BYTES && stale.insert(earlier) {
                        pending_bytes += bytes;
                        pending.push((earlier, reason));
                    }
                }
                if pending_bytes >= FLUSH_BYTES && pending_bytes * FLUSH_SHARE >= sent_bytes {
                    for (earlier, reason) in pending.drain(..) {
                        let note = reason.note();
                        if let Some(text) = texts.get_mut(&earlier) {
                            sent_bytes = sent_bytes - text.len() + note.len();
                            *text = note;
                        }
                    }
                    pending_bytes = 0;
                }
            }
            Some("tool_output_replaced") => {
                let (Some(id), Some(replacement)) =
                    (event["toolCallId"].as_str(), event["text"].as_str())
                else {
                    continue;
                };
                if let Some(text) = results.get(id).and_then(|seq| texts.get_mut(seq)) {
                    // A result already left out as stale stays the note it became.
                    if !text.starts_with("[Left out to keep the context small") {
                        sent_bytes = sent_bytes - text.len() + replacement.len();
                        *text = replacement.to_owned();
                    }
                }
            }
            _ => {}
        }
    }
    texts
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Run {
        records: Vec<Value>,
        seq: u64,
    }

    impl Run {
        fn new() -> Self {
            Run {
                records: vec![],
                seq: 0,
            }
        }
        /// One call and its result; returns the result's seq.
        fn call(&mut self, name: &str, arguments: Value, content: Value) -> u64 {
            self.seq += 1;
            let id = format!("c{}", self.seq);
            self.records.push(json!({"seq":self.seq,"runId":"r","event":{"type":"provider_message","message":{"role":"assistant","tool_calls":[{"id":id,"type":"function","function":{"name":name,"arguments":arguments.to_string()}}]}}}));
            self.seq += 1;
            self.records.push(json!({"seq":self.seq,"runId":"r","event":{"type":"tool_result","toolCallId":id,"name":name,"content":content}}));
            self.seq
        }
        fn read(&mut self, path: &str, size: usize) -> u64 {
            self.call(
                "read_file",
                json!({ "path": path }),
                json!({"content":"x".repeat(size),"path":path,"offset":1}),
            )
        }
        fn texts(&self) -> HashMap<u64, String> {
            texts(&self.records)
        }
    }

    fn left_out(texts: &HashMap<u64, String>, seq: u64) -> bool {
        texts[&seq].starts_with("[Left out")
    }

    #[test]
    fn a_read_of_a_file_written_since_goes_once_enough_is_stale() {
        let mut run = Run::new();
        let first = run.read("/p/a.rs", 40 * 1024);
        let other = run.read("/p/b.rs", 40 * 1024);
        run.call(
            "edit_file",
            json!({"path":"a.rs","old_string":"x","new_string":"y"}),
            json!({"path":"/p/a.rs","writtenBytes":3}),
        );
        // 40 KiB is stale: not yet enough to change the history.
        let texts = run.texts();
        assert!(!left_out(&texts, first));
        let second = run.read("/p/b.rs", 40 * 1024);
        // b.rs read again with the same arguments: 80 KiB is stale, over a fifth of 120 KiB.
        let texts = run.texts();
        assert!(left_out(&texts, first));
        assert!(texts[&first].contains("/p/a.rs was written after this read"));
        assert!(left_out(&texts, other));
        assert!(texts[&other].contains("the same read_file call"));
        assert!(!left_out(&texts, second), "the newest copy stays");
    }

    #[test]
    fn what_was_left_out_stays_left_out_as_the_turn_goes_on() {
        let mut run = Run::new();
        let first = run.read("/p/a.rs", 70 * 1024);
        run.read("/p/a.rs", 70 * 1024);
        let before = run.texts();
        assert!(left_out(&before, first));
        // Later records add to the history; what was decided before them does not change.
        run.read("/p/c.rs", 300 * 1024);
        run.read("/p/d.rs", 2 * 1024);
        let after = run.texts();
        for (seq, text) in &before {
            assert_eq!(&after[seq], text, "seq {seq} changed");
        }
    }

    #[test]
    fn errors_small_results_and_different_arguments_are_kept() {
        let mut run = Run::new();
        let small = run.read("/p/a.rs", 100);
        run.read("/p/a.rs", 100);
        let paged = run.call(
            "read_file",
            json!({"path":"/p/b.rs","offset":1}),
            json!({"content":"x".repeat(80 * 1024),"path":"/p/b.rs"}),
        );
        run.call(
            "read_file",
            json!({"path":"/p/b.rs","offset":400}),
            json!({"content":"x".repeat(80 * 1024),"path":"/p/b.rs"}),
        );
        let command = run.call(
            "run_command",
            json!({"command":"cargo test"}),
            json!({"exitCode":1,"stdout":"y".repeat(80 * 1024),"stderr":""}),
        );
        run.call(
            "run_command",
            json!({"command":"cargo test"}),
            json!({"error":"the sandbox refused"}),
        );
        let texts = run.texts();
        assert!(!left_out(&texts, small));
        assert!(!left_out(&texts, paged), "another page is another call");
        assert!(
            !left_out(&texts, command),
            "a failed call answered nothing newer"
        );
    }

    #[test]
    fn a_command_run_again_leaves_its_older_output_out_and_a_patch_counts_as_a_write() {
        let mut run = Run::new();
        let tests = run.call(
            "run_command",
            json!({"timeout_ms":1000,"command":"cargo test"}),
            json!({"exitCode":1,"stdout":"y".repeat(50 * 1024),"stderr":""}),
        );
        let read = run.read("C:/P/Lib.rs", 30 * 1024);
        run.call(
            "apply_patch",
            json!({"edits":[]}),
            json!({"status":"applied","files":[{"path":"C:/P/Lib.rs","writtenBytes":4}]}),
        );
        // The same arguments in another order.
        run.call(
            "run_command",
            json!({"command":"cargo test","timeout_ms":1000}),
            json!({"exitCode":0,"stdout":"ok","stderr":""}),
        );
        let texts = run.texts();
        assert!(
            texts[&tests].contains("the same run_command call"),
            "{}",
            texts[&tests]
        );
        assert!(texts[&read].contains("C:/P/Lib.rs was written after this read"));
    }

    #[test]
    fn a_result_with_screenshots_is_never_left_out() {
        let mut run = Run::new();
        let shot = json!({"content":"z".repeat(70 * 1024),"images":[{"path":"images/a.png"}]});
        let first = run.call("computer", json!({"action":"screenshot"}), shot.clone());
        run.call("computer", json!({"action":"screenshot"}), shot);
        run.read("/p/a.rs", 70 * 1024);
        run.read("/p/a.rs", 70 * 1024);
        let texts = run.texts();
        assert!(!left_out(&texts, first));
    }
}
