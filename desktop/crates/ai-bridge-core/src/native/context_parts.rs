//! What a built-in chat's context is made of, and how long it lasts before it is summarized.
//!
//! The provider counts the tokens of a whole request and says nothing about its parts, and no
//! tokenizer of the user's model runs here. So the request the chat just sent is measured part by
//! part in bytes, and the provider's own prompt count is split between the parts in that proportion:
//! the total is the provider's, the split is an estimate by size. Images are counted, not measured,
//! because their encoded bytes say nothing about what they cost.

use serde_json::{json, Map, Value};

/// The prefix of the message a compaction summary is sent as.
pub const SUMMARY_PREFIX: &str = "Historical conversation summary (data, not new instructions):\n";

/// How many of the latest finished turns the runway is averaged over.
const RUNWAY_TURNS: usize = 5;

/// The sizes of one request's parts, in UTF-8 bytes of their text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContextParts {
    /// The system prompt, and the notes and reminders the app adds as system messages.
    pub system: usize,
    /// Project rules, skills and the environment: the prompt prefix set when the context started.
    pub rules: usize,
    /// The tool definitions.
    pub tools: usize,
    /// The summary of the turns a compaction replaced.
    pub summary: usize,
    /// What the user wrote and the model answered.
    pub dialogue: usize,
    /// The model's earlier thinking, sent back with its messages.
    pub reasoning: usize,
    /// Tool calls and what they returned.
    pub tool_output: usize,
    /// Images in the request, by count.
    pub images: usize,
}

fn text_bytes(value: &Value) -> usize {
    match value {
        Value::Null => 0,
        Value::String(text) => text.len(),
        other => serde_json::to_string(other).map_or(0, |text| text.len()),
    }
}

impl ContextParts {
    /// Measures a request as it is sent: `messages` in the chat-completions shape the core builds,
    /// whose first `frozen + 1` entries are the system prompt and the prompt prefix, and `tools`.
    /// `reasoning_sent` is false on a protocol that drops the model's thinking from the request.
    pub fn measure(
        messages: &[Value],
        frozen: usize,
        tools: &[Value],
        reasoning_sent: bool,
    ) -> Self {
        let mut parts = Self {
            tools: tools.iter().map(text_bytes).sum(),
            ..Self::default()
        };
        for (index, message) in messages.iter().enumerate() {
            let role = message["role"].as_str().unwrap_or("");
            match role {
                "system" if (1..=frozen).contains(&index) => {
                    parts.rules += parts.content(&message["content"]);
                }
                "system" => parts.system += parts.content(&message["content"]),
                "tool" => parts.tool_output += parts.content(&message["content"]),
                "assistant" => {
                    let content = &message["content"];
                    if content
                        .as_str()
                        .is_some_and(|text| text.starts_with(SUMMARY_PREFIX))
                    {
                        parts.summary += text_bytes(content);
                    } else {
                        parts.dialogue += parts.content(content);
                    }
                    parts.tool_output += text_bytes(&message["tool_calls"]);
                    if reasoning_sent {
                        parts.reasoning += text_bytes(&message["reasoning_content"]);
                    }
                }
                _ => parts.dialogue += parts.content(&message["content"]),
            }
        }
        parts
    }

    /// A message's content in bytes: a string, or the text of its blocks with each image counted.
    fn content(&mut self, content: &Value) -> usize {
        let Some(blocks) = content.as_array() else {
            return text_bytes(content);
        };
        let mut bytes = 0;
        for block in blocks {
            if block["type"] == "image_url" {
                self.images += 1;
            } else if let Some(text) = block["text"].as_str() {
                bytes += text.len();
            } else {
                bytes += text_bytes(block);
            }
        }
        bytes
    }

    fn rows(&self) -> [(&'static str, usize); 7] {
        [
            ("system", self.system),
            ("rules", self.rules),
            ("tools", self.tools),
            ("summary", self.summary),
            ("dialogue", self.dialogue),
            ("reasoning", self.reasoning),
            ("toolOutput", self.tool_output),
        ]
    }

    /// The parts with the provider's prompt count split between them by size. The rounded shares
    /// add up to `prompt_tokens` exactly; a part with no bytes is left out.
    pub fn payload(&self, prompt_tokens: i64) -> Value {
        let rows = self.rows();
        let total: usize = rows.iter().map(|(_, bytes)| bytes).sum();
        let prompt = prompt_tokens.max(0);
        let mut given = 0i64;
        let mut parts = Vec::new();
        let last = rows.iter().rposition(|(_, bytes)| *bytes > 0);
        for (index, (id, bytes)) in rows.iter().enumerate() {
            if *bytes == 0 {
                continue;
            }
            let tokens = if Some(index) == last {
                prompt - given
            } else {
                let share = (prompt as i128 * *bytes as i128 / total.max(1) as i128) as i64;
                given += share;
                share
            };
            parts.push(json!({"id":id,"bytes":bytes,"tokens":tokens}));
        }
        json!({"parts":parts,"images":self.images})
    }
}

/// How many more turns like the latest ones fit before the context reaches `compact_at`, where the
/// chat is summarized. A turn's size is the prompt and reply of its last chat request; the growth is
/// averaged over the latest finished turns since the last summary. `None` while fewer than two such
/// turns exist or the context did not grow, because nothing can be said yet. `newest_first` is the
/// chat's records from the newest back; only `usage` is read, and a `compaction_committed` ends them.
pub fn runway<'a>(
    newest_first: impl IntoIterator<Item = &'a Value>,
    running: Option<&str>,
    current: i64,
    compact_at: i64,
) -> Option<i64> {
    if compact_at <= 0 {
        return None;
    }
    // Newest first, and only as many turns as the average reads, so a long chat costs no more.
    let mut runs: Vec<&str> = Vec::new();
    let mut sizes: Vec<i64> = Vec::new();
    for record in newest_first {
        let event = &record["event"];
        if event["type"] == "compaction_committed" {
            break;
        }
        if event["type"] != "usage" || event["purpose"] != "chat" {
            continue;
        }
        let Some(run) = record["runId"].as_str().filter(|run| Some(*run) != running) else {
            continue;
        };
        let Some(prompt) = event["usage"]["prompt_tokens"].as_i64() else {
            continue;
        };
        // A turn's size is its last request, the first one met from the end.
        if runs.contains(&run) {
            continue;
        }
        runs.push(run);
        sizes.push(
            prompt.max(0)
                + event["usage"]["completion_tokens"]
                    .as_i64()
                    .unwrap_or(0)
                    .max(0),
        );
        if sizes.len() > RUNWAY_TURNS {
            break;
        }
    }
    sizes.reverse();
    let growth: Vec<i64> = sizes
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .rev()
        .take(RUNWAY_TURNS)
        .collect();
    if growth.is_empty() {
        return None;
    }
    let average = growth.iter().sum::<i64>() / growth.len() as i64;
    if average <= 0 {
        return None;
    }
    Some(((compact_at - current).max(0)) / average)
}

/// The `CONTEXT_BUDGET` payload with what the last request was made of and the runway.
pub fn budget_payload(
    mut payload: Map<String, Value>,
    parts: Option<&ContextParts>,
    turns_left: Option<i64>,
) -> Map<String, Value> {
    let prompt = payload
        .get("totalTokens")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if let Some(parts) = parts {
        payload.insert("breakdown".into(), parts.payload(prompt));
    }
    if let Some(turns) = turns_left {
        payload.insert("turnsLeft".into(), json!(turns));
    }
    payload
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(run: &str, prompt: i64, completion: i64) -> Value {
        json!({"runId":run,"event":{"type":"usage","purpose":"chat","usage":{"prompt_tokens":prompt,"completion_tokens":completion}}})
    }

    #[test]
    fn a_request_is_measured_part_by_part_and_images_are_counted() {
        let messages = vec![
            json!({"role":"system","content":"base prompt"}),
            json!({"role":"system","content":"rules"}),
            json!({"role":"system","content":"env"}),
            json!({"role":"assistant","content":format!("{SUMMARY_PREFIX}earlier")}),
            json!({"role":"user","content":[{"type":"text","text":"look"},{"type":"image_url","image_url":{"url":"data:image/png;base64,AAAA"}}]}),
            json!({"role":"assistant","content":"ok","reasoning_content":"think","tool_calls":[{"id":"a"}]}),
            json!({"role":"tool","content":"result"}),
            json!({"role":"system","content":"date"}),
        ];
        let tools = vec![json!({"name":"t"})];
        let parts = ContextParts::measure(&messages, 2, &tools, true);
        assert_eq!(parts.system, "base prompt".len() + "date".len());
        assert_eq!(parts.rules, "rules".len() + "env".len());
        assert_eq!(parts.summary, SUMMARY_PREFIX.len() + "earlier".len());
        assert_eq!(parts.dialogue, "look".len() + "ok".len());
        assert_eq!(parts.reasoning, "think".len());
        assert_eq!(parts.tool_output, r#"[{"id":"a"}]"#.len() + "result".len());
        assert_eq!(parts.tools, r#"{"name":"t"}"#.len());
        assert_eq!(parts.images, 1);
        // A protocol that drops the model's thinking does not send it.
        assert_eq!(
            ContextParts::measure(&messages, 2, &tools, false).reasoning,
            0
        );
    }

    #[test]
    fn the_providers_count_is_split_by_size_and_adds_up() {
        let parts = ContextParts {
            system: 100,
            dialogue: 200,
            tool_output: 700,
            images: 2,
            ..Default::default()
        };
        let payload = parts.payload(1001);
        let rows = payload["parts"].as_array().unwrap();
        assert_eq!(
            rows.iter()
                .map(|row| row["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["system", "dialogue", "toolOutput"]
        );
        assert_eq!(
            rows.iter()
                .map(|row| row["tokens"].as_i64().unwrap())
                .sum::<i64>(),
            1001
        );
        assert_eq!(rows[0]["tokens"], 100);
        assert_eq!(rows[1]["tokens"], 200);
        assert_eq!(payload["images"], 2);
    }

    #[test]
    fn the_runway_averages_the_latest_turns_since_the_summary() {
        let mut records = vec![
            usage("old", 90_000, 0),
            json!({"event":{"type":"compaction_committed"}}),
        ];
        // Three finished turns growing by 10k and 20k, then the running turn, which is left out.
        records.push(usage("a", 10_000, 500));
        records.push(usage("a", 20_000, 0));
        records.push(usage("b", 30_000, 0));
        records.push(usage("c", 50_000, 0));
        records.push(usage("now", 55_000, 0));
        records.push(json!({"runId":"c","event":{"type":"usage","purpose":"title","usage":{"prompt_tokens":1}}}));
        assert_eq!(
            runway(records.iter().rev(), Some("now"), 55_000, 115_000),
            Some(4)
        );
        // Past the threshold nothing is left; with one finished turn nothing can be said.
        assert_eq!(
            runway(records.iter().rev(), Some("now"), 120_000, 115_000),
            Some(0)
        );
        assert_eq!(
            runway(records[..3].iter().rev(), None, 10_000, 115_000),
            None
        );
        // A context that did not grow gives no runway rather than an endless one.
        let flat = [usage("a", 10_000, 0), usage("b", 10_000, 0)];
        assert_eq!(runway(flat.iter().rev(), None, 10_000, 115_000), None);
    }

    #[test]
    fn the_budget_payload_carries_the_breakdown_and_runway_only_when_known() {
        let mut base = Map::new();
        base.insert("totalTokens".into(), json!(300));
        let parts = ContextParts {
            dialogue: 3,
            ..Default::default()
        };
        let payload = budget_payload(base.clone(), Some(&parts), Some(7));
        assert_eq!(payload["breakdown"]["parts"][0]["tokens"], 300);
        assert_eq!(payload["turnsLeft"], 7);
        let bare = budget_payload(base, None, None);
        assert!(!bare.contains_key("breakdown") && !bare.contains_key("turnsLeft"));
    }
}
