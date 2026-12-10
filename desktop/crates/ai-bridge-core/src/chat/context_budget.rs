//! How much context a session has used and how much its model allows.
//!
//! Ports `backend/src/core/features/context-budget.ts` and `context-budget.persistence.test.ts`
//! (and `ContextBudget.modelNames` from `text-only-models.test.ts`). The latest request usage is
//! tracked, never cumulative billing totals; provider errors take precedence over the CLI's model
//! tables. No transcript or credential is persisted - only a hash of the model name and its
//! numeric limit, under `~/.ai-bridge/context-limits/<hash of the provider scope>.json`.
//!
//! The session driver pushes [`ContextBudget::view`] as `CONTEXT_BUDGET` after the events that move
//! it, and passes [`ContextBudget::launch_env`] to the CLI (auto-compaction thresholds for
//! gateways whose window is below the CLI's table). API recovery (R3) reads the same budget to
//! decide when to compact before a send ([`ContextBudget::should_compact`]).

use crate::cli::Env;
use crate::sessions::js::is_truthy;
use crate::settings::atomic_json::update_json_file;
use crate::settings::claude::read_json_file_safe;
use crate::time::{millis_from_iso, now_millis};
use regex::{Regex, RegexBuilder};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const CACHE_TTL_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const SAFETY_TOKENS: i64 = 8000;
pub const COMPACT_PERCENT: i64 = 75;
/// How much of a reopened session's transcript is read to restore its usage.
const TRANSCRIPT_TAIL_BYTES: u64 = 2 * 1024 * 1024;

/// A positive safe integer from a JSON number or a numeric string (`,` and `_` separators are
/// ignored, as `positive` did).
fn positive(value: Option<&Value>) -> Option<i64> {
    let number = match value? {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => {
            let cleaned: String = text.chars().filter(|c| *c != ',' && *c != '_').collect();
            cleaned.trim().parse::<f64>().ok()?
        }
        _ => return None,
    };
    const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
    (number.fract() == 0.0 && number > 0.0 && number <= MAX_SAFE).then_some(number as i64)
}

fn record(value: Option<&Value>) -> Map<String, Value> {
    value
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// `String(value)` for the values an env record holds.
fn js_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".to_owned(),
        other => other.to_string(),
    }
}

/// `value ?? ''`
fn or_empty(value: Option<&Value>) -> Value {
    match value {
        None | Some(Value::Null) => Value::String(String::new()),
        Some(other) => other.clone(),
    }
}

/// `undefined` is `null` inside `JSON.stringify([...])`.
fn or_null(value: Option<&Value>) -> Value {
    value.cloned().unwrap_or(Value::Null)
}

fn context_limit_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        RegexBuilder::new(
            r"(?:maximum context length|context (?:window|length)(?: limit)?|maximum context window)(?:\s*(?:is|of|:|=))?\s*([\d,]+)\s*tokens",
        )
        .case_insensitive(true)
        .build()
        .expect("a fixed pattern")
    })
}

fn input_tokens_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        RegexBuilder::new(r"(?:prompt contains at leas[et]\s+|input_tokens?\s*[=:]\s*)([\d,]+)")
            .case_insensitive(true)
            .build()
            .expect("a fixed pattern")
    })
}

fn tokens_above_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        RegexBuilder::new(r"([\d,]+)\s*tokens?\s*>\s*([\d,]+)")
            .case_insensitive(true)
            .build()
            .expect("a fixed pattern")
    })
}

fn maximum_tokens_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        RegexBuilder::new(r"maximum\s+(?:of\s+)?([\d,]+)\s+tokens")
            .case_insensitive(true)
            .build()
            .expect("a fixed pattern")
    })
}

fn family_alias_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN
        .get_or_init(|| Regex::new(r"^(opus|sonnet|haiku)(?:\[.*\])?$").expect("a fixed pattern"))
}

/// The context limit a provider error states ("maximum context length is 126000 tokens").
pub fn context_limit_from_error(text: &str) -> Option<i64> {
    if let Some(captures) = context_limit_pattern().captures(text) {
        return positive(Some(&Value::String(captures.get(1)?.as_str().to_owned())));
    }
    if let Some(captures) = tokens_above_pattern().captures(text) {
        return positive(Some(&Value::String(captures.get(2)?.as_str().to_owned())));
    }
    let captures = maximum_tokens_pattern().captures(text)?;
    positive(Some(&Value::String(captures.get(1)?.as_str().to_owned())))
}

/// The size of the refused prompt a provider error states ("your prompt contains at least 196065 input
/// tokens", "input_tokens=196065").
pub fn input_tokens_from_error(text: &str) -> Option<i64> {
    let captures = input_tokens_pattern().captures(text)?;
    positive(Some(&Value::String(captures[1].to_owned())))
}

/// The `CONTEXT_BUDGET` payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextBudgetView {
    pub model: String,
    pub total_tokens: i64,
    pub context_window: i64,
    pub max_output_tokens: i64,
    pub compact_at: i64,
    /// How much of the last prompt the provider served from its cache. `None` when it said nothing
    /// about a cache, so the payload has no such field and the label shows nothing.
    pub cached_prompt_tokens: Option<i64>,
}

impl ContextBudgetView {
    pub fn to_payload(&self) -> Map<String, Value> {
        let mut payload = Map::new();
        payload.insert("model".into(), json!(self.model));
        payload.insert("totalTokens".into(), json!(self.total_tokens));
        payload.insert("contextWindow".into(), json!(self.context_window));
        payload.insert("maxOutputTokens".into(), json!(self.max_output_tokens));
        payload.insert("compactAt".into(), json!(self.compact_at));
        if let Some(cached) = self.cached_prompt_tokens {
            payload.insert("cachedPromptTokens".into(), json!(cached));
        }
        payload
    }
}

#[derive(Debug, Clone)]
pub struct ContextBudget {
    /// What decides whether a budget built for one configuration may keep serving another: a
    /// gateway or config-dir change must never reuse another provider's limits.
    pub configuration_key: String,
    pub model: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub has_usage: bool,
    /// The part of `input_tokens` the provider served from its cache, when it says so.
    pub cached_prompt_tokens: Option<i64>,
    reported_window: Option<i64>,
    reported_output: Option<i64>,
    limits: HashMap<String, i64>,
    configured_window: Option<i64>,
    configured_output: Option<i64>,
    /// Where a native profile wants the automatic summary at the latest (`compactAt`), however
    /// large the window is. `None` for the CLI, whose compaction the CLI runs.
    working_budget: Option<i64>,
    env: Map<String, Value>,
    cache_file: PathBuf,
    gateway: bool,
}

impl ContextBudget {
    /// `settings` are the merged Claude settings, `inherited` the environment the CLI will run in
    /// (with the project's `CLAUDE_CONFIG_DIR` applied), `data_dir` the `~/.ai-bridge` folder.
    pub fn new(
        settings: &Map<String, Value>,
        inherited: &Env,
        model: Option<&str>,
        data_dir: &Path,
    ) -> Self {
        let mut env: Map<String, Value> = inherited
            .iter()
            .map(|(name, value)| (name.to_owned(), Value::String(value.to_owned())))
            .collect();
        env.extend(record(settings.get("env")));
        let env_value = |name: &str| env.get(name);

        let model = match model.filter(|m| !m.is_empty() && *m != "default") {
            Some(model) => model.to_owned(),
            None => {
                let from_env = env_value("ANTHROPIC_MODEL").filter(|v| is_truthy(Some(v)));
                let from_settings = settings.get("model").filter(|v| is_truthy(Some(v)));
                from_env
                    .or(from_settings)
                    .map_or_else(|| "default".to_owned(), js_string)
            }
        };
        let configured_window = positive(env_value("CLAUDE_CODE_MAX_CONTEXT_TOKENS"));
        let configured_output = positive(env_value("CLAUDE_CODE_MAX_OUTPUT_TOKENS"));
        let base_url = env_value("ANTHROPIC_BASE_URL").filter(|v| is_truthy(Some(v)));
        let gateway = base_url.is_some_and(|url| {
            let url = js_string(url);
            url != "https://api.anthropic.com" && url != "https://api.anthropic.com/"
        });
        let scope = sha256_hex(
            &json!([
                or_empty(
                    inherited
                        .get("CLAUDE_CONFIG_DIR")
                        .map(|s| Value::String(s.to_owned()))
                        .as_ref()
                ),
                or_empty(env_value("ANTHROPIC_BASE_URL")),
                or_empty(env_value("ANTHROPIC_BEDROCK_BASE_URL")),
                or_empty(env_value("ANTHROPIC_VERTEX_BASE_URL")),
                or_empty(env_value("CLAUDE_CODE_USE_BEDROCK")),
                or_empty(env_value("CLAUDE_CODE_USE_VERTEX")),
                or_empty(env_value("ANTHROPIC_DEFAULT_OPUS_MODEL")),
                or_empty(env_value("ANTHROPIC_DEFAULT_SONNET_MODEL")),
            ])
            .to_string(),
        );
        let configuration_key = sha256_hex(
            &json!([
                scope,
                configured_window,
                configured_output,
                or_null(env_value("CLAUDE_CODE_AUTO_COMPACT_WINDOW")),
                or_null(env_value("CLAUDE_AUTOCOMPACT_PCT_OVERRIDE")),
                or_null(env_value("ANTHROPIC_MODEL")),
                or_null(settings.get("model")),
            ])
            .to_string(),
        );
        Self {
            configuration_key,
            model,
            input_tokens: 0,
            output_tokens: 0,
            has_usage: false,
            cached_prompt_tokens: None,
            reported_window: None,
            reported_output: None,
            limits: HashMap::new(),
            configured_window,
            configured_output,
            working_budget: None,
            cache_file: data_dir
                .join("context-limits")
                .join(format!("{scope}.json")),
            gateway,
            env,
        }
    }

    /// A native provider profile: the gateway endpoint and exact model decide the cache scope, and
    /// the user may set a context window. There is no Claude model table here; only the learned
    /// limit and the user setting are known.
    pub fn native(
        model: &str,
        endpoint: &str,
        data_dir: &Path,
        configured_window: Option<i64>,
    ) -> Self {
        let scope = sha256_hex(&json!(["native", endpoint, model]).to_string());
        Self {
            configuration_key: scope.clone(),
            model: model.to_owned(),
            input_tokens: 0,
            output_tokens: 0,
            has_usage: false,
            cached_prompt_tokens: None,
            reported_window: None,
            reported_output: None,
            limits: HashMap::new(),
            configured_window: configured_window.filter(|window| *window > 0),
            configured_output: None,
            working_budget: None,
            env: Map::new(),
            cache_file: data_dir
                .join("context-limits")
                .join(format!("{scope}.json")),
            gateway: true,
        }
    }

    /// Restore the limits learned earlier and, for a reopened session, its last usage, so a
    /// preflight can run before the first API request. `session` is the session id and the folder
    /// of Claude's transcripts for its project. Never fails: the cache is optional, and a missing
    /// or unreadable transcript leaves native CLI compaction in charge.
    pub async fn load(&mut self, session: Option<(&str, &Path)>) {
        let cached = read_json_file_safe(&self.cache_file).await;
        let now = now_millis();
        for (key, value) in &cached {
            let row = record(Some(value));
            let limit = positive(row.get("limit"));
            let at = row.get("at").and_then(Value::as_f64);
            if let (Some(limit), Some(at)) = (limit, at) {
                if (now as f64 - at) < CACHE_TTL_MS as f64 && at <= now as f64 {
                    self.limits.insert(key.clone(), limit);
                }
            }
        }
        let Some((session_id, sessions_dir)) = session else {
            return;
        };
        if session_id.is_empty()
            || !session_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return;
        }
        // Reopened sessions need a preflight before their first API request too. Read at most
        // 2 MiB; never load a large conversation into memory.
        let path = sessions_dir.join(format!("{session_id}.jsonl"));
        let Ok(Ok((text, truncated))) =
            tokio::task::spawn_blocking(move || read_transcript_tail(&path)).await
        else {
            return;
        };
        let mut lines = text.split('\n');
        if truncated {
            lines.next();
        }
        for line in lines {
            // A partial trailing entry is not a failure.
            let Ok(event) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if is_truthy(event.get("isSidechain")) {
                continue;
            }
            self.observe(&event);
            let timestamp = event
                .get("timestamp")
                .and_then(Value::as_str)
                .and_then(millis_from_iso);
            let is_error = is_truthy(event.get("isApiErrorMessage"))
                || is_truthy(event.get("is_api_error_message"));
            if is_error && timestamp.is_none_or(|at| (now - at) < CACHE_TTL_MS) {
                if let Some(blocks) = event
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_array)
                {
                    let text: Vec<&str> = blocks
                        .iter()
                        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                        .filter_map(|b| b.get("text").and_then(Value::as_str))
                        .collect();
                    self.learn_error(&text.join("\n"));
                }
            }
        }
    }

    /// What a native gateway's model list says, or the default for its model. It ranks as the CLI's
    /// reported limits do: below the user's setting and below a limit learned from a provider error.
    /// Answers whether anything changed, so the caller knows to publish.
    pub fn report_limits(&mut self, window: Option<i64>, output: Option<i64>) -> bool {
        let changed = self.reported_window != window || self.reported_output != output;
        self.reported_window = window;
        self.reported_output = output;
        changed
    }

    pub fn set_model(&mut self, model: &str) {
        if model == self.model {
            return;
        }
        self.model = model.to_owned();
        self.reported_window = None;
        self.reported_output = None;
        self.input_tokens = 0;
        self.output_tokens = 0;
        self.has_usage = false;
    }

    /// The model's id, plus the ids the env maps it to while it is `default` or a family alias
    /// (`ANTHROPIC_DEFAULT_SONNET_MODEL` and so on). Before the CLI's first init names the real
    /// model, these are the only names a gateway's model goes by.
    pub fn model_names(&self) -> Vec<String> {
        let alias = family_alias_pattern()
            .captures(&self.model)
            .map(|c| c[1].to_owned());
        if self.model != "default" && alias.is_none() {
            return vec![self.model.clone()];
        }
        let families: Vec<String> = match alias {
            Some(alias) => vec![alias],
            None => ["opus", "sonnet", "haiku"]
                .iter()
                .map(|f| (*f).to_owned())
                .collect(),
        };
        let mut names = vec![self.model.clone()];
        for family in families {
            let key = format!("ANTHROPIC_DEFAULT_{}_MODEL", family.to_uppercase());
            if let Some(Value::String(name)) = self.env.get(&key) {
                if !name.is_empty() {
                    names.push(name.clone());
                }
            }
        }
        names
    }

    /// A provider error stating the context limit: remember it, persist it (a hash of the model
    /// name and the number, nothing else) and take the prompt size it reports as the usage.
    pub fn learn_error(&mut self, text: &str) {
        let Some(limit) = context_limit_from_error(text) else {
            return;
        };
        let key = self.model_key();
        self.limits.insert(key.clone(), limit);
        self.persist(key, limit);
        if let Some(captures) = input_tokens_pattern().captures(text) {
            let reported = positive(Some(&Value::String(captures[1].to_owned())));
            self.input_tokens = reported.unwrap_or(self.input_tokens);
            self.has_usage = true;
            // That prompt was refused, so nothing of it came from a cache.
            self.cached_prompt_tokens = None;
        }
    }

    /// Fire and forget, as `void updateJsonFile(...).catch(() => {})`. Skipped when there is no
    /// runtime to write on.
    fn persist(&self, key: String, limit: i64) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let file = self.cache_file.clone();
        runtime.spawn(async move {
            let now = now_millis();
            let outcome = update_json_file(&file, move |current| {
                let mut kept: Vec<(String, Value)> = current
                    .into_iter()
                    .filter(|(k, v)| {
                        k != &key
                            && v.get("at")
                                .and_then(Value::as_f64)
                                .is_some_and(|at| (now as f64 - at) < CACHE_TTL_MS as f64)
                    })
                    .collect();
                // `.slice(-127)`: the newest 127 survive.
                if kept.len() > 127 {
                    kept.drain(..kept.len() - 127);
                }
                let mut next: Map<String, Value> = kept.into_iter().collect();
                next.insert(key, json!({ "limit": limit, "at": now }));
                Ok(Some(next))
            })
            .await;
            if !outcome.is_ok() {
                tracing::debug!("could not persist a learned context limit");
            }
        });
    }

    /// Follow one CLI stream event (or one transcript entry).
    pub fn observe(&mut self, event: &Value) {
        if is_truthy(event.get("parent_tool_use_id")) || is_truthy(event.get("parentToolUseID")) {
            return;
        }
        let message = record(event.get("message"));
        let kind = event.get("type").and_then(Value::as_str);
        let subtype = event.get("subtype").and_then(Value::as_str);
        if kind == Some("system") && subtype == Some("init") {
            if let Some(model) = event.get("model").and_then(Value::as_str) {
                self.set_model(model);
            }
        }
        if kind == Some("assistant")
            && !is_truthy(event.get("is_api_error_message"))
            && !is_truthy(event.get("isApiErrorMessage"))
            && !is_truthy(event.get("error"))
        {
            if let Some(model) = message.get("model").and_then(Value::as_str) {
                if model != "<synthetic>" {
                    self.set_model(model);
                }
            }
            let usage = record(message.get("usage"));
            if let Some(input) = usage
                .get("input_tokens")
                .and_then(Value::as_i64)
                .filter(|n| *n >= 0)
            {
                self.input_tokens = input
                    + positive(usage.get("cache_creation_input_tokens")).unwrap_or(0)
                    + positive(usage.get("cache_read_input_tokens")).unwrap_or(0);
                self.output_tokens = positive(usage.get("output_tokens")).unwrap_or(0);
                self.has_usage = true;
            }
        }
        if kind == Some("system") && subtype == Some("compact_boundary") {
            // pre_tokens describes the discarded context, not the new summary size.
            self.input_tokens = 0;
            self.output_tokens = 0;
            self.has_usage = false;
        }
        if kind == Some("result") {
            let usage = record(event.get("modelUsage"));
            let keys: Vec<&String> = usage.keys().collect();
            let alias = family_alias_pattern()
                .captures(&self.model)
                .map(|c| c[1].to_owned());
            let matching_alias: Vec<&&String> = match &alias {
                Some(alias) => keys
                    .iter()
                    .filter(|key| key.contains(alias.as_str()))
                    .collect(),
                None => Vec::new(),
            };
            let without_suffix = match self.model.find('[') {
                Some(at) if self.model.ends_with(']') => self.model[..at].to_owned(),
                _ => self.model.clone(),
            };
            let entry = usage
                .get(&self.model)
                .or_else(|| usage.get(&without_suffix))
                .or_else(|| {
                    if matching_alias.len() == 1 {
                        usage.get(matching_alias[0].as_str())
                    } else if self.model == "default" && keys.len() == 1 {
                        usage.get(keys[0].as_str())
                    } else {
                        None
                    }
                });
            let data = record(entry);
            self.reported_window = positive(data.get("contextWindow")).or(self.reported_window);
            self.reported_output = positive(data.get("maxOutputTokens")).or(self.reported_output);
        }
    }

    fn model_key(&self) -> String {
        sha256_hex(&self.model)
    }

    fn learned_limit(&self) -> bool {
        self.limits.contains_key(&self.model_key())
    }

    /// The smallest known limit, used for compaction reservations; the displayed window follows
    /// the explicit user setting.
    fn effective_window(&self) -> i64 {
        [
            self.configured_window,
            self.limits.get(&self.model_key()).copied(),
            self.reported_window,
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(0)
    }

    /// The context window in tokens, 0 when unknown. An explicit user setting wins, then a limit
    /// learned from a provider error, then what the provider reported.
    pub fn window(&self) -> i64 {
        self.configured_window
            .or_else(|| self.limits.get(&self.model_key()).copied())
            .or(self.reported_window)
            .unwrap_or(0)
    }

    pub fn max_output(&self) -> i64 {
        // modelUsage reports a capability cap, not necessarily the requested output budget.
        // Never turn a 128K capability into a 128K reservation by accident.
        let base = self
            .configured_output
            .unwrap_or(32000)
            .min(self.reported_output.unwrap_or(i64::MAX));
        // Keep long generated answers from reserving most of a constrained gateway window,
        // unless the user set the output budget. Only the room left in a known window still
        // bounds it.
        let window = self.window();
        let learned = self.learned_limit();
        let constrained = self.gateway || self.configured_window.is_some() || learned;
        let headroom = if window > 0 && self.has_usage {
            (window - self.input_tokens - self.output_tokens - SAFETY_TOKENS).max(1024)
        } else {
            i64::MAX
        };
        let unconfirmed_gateway = self.gateway && self.configured_window.is_none() && !learned;
        let guard = if self.configured_output.is_some() {
            i64::MAX
        } else if window > 0 && !unconfirmed_gateway {
            (window / 10).max(1024)
        } else {
            8192
        };
        if constrained {
            base.min(guard).min(headroom)
        } else {
            base
        }
    }

    /// A native profile's working budget: the automatic summary starts there at the latest. It is
    /// the user's choice of how much a request may carry, not a guess at the window, so it holds
    /// with an unknown window too.
    pub fn set_working_budget(&mut self, tokens: Option<i64>) {
        self.working_budget = tokens.filter(|tokens| *tokens > 0);
    }

    /// The token count at which the conversation should be compacted: the lower of the window's
    /// point and the working budget, 0 when neither is known.
    pub fn compact_at(&self) -> i64 {
        let window = self.effective_window();
        let by_window = if window == 0 {
            0
        } else {
            let safety = SAFETY_TOKENS.min(window / 8).max(256);
            let reserved = self
                .max_output()
                .saturating_add(safety)
                .min(window.saturating_sub(1));
            1.max((window * COMPACT_PERCENT / 100).min(window.saturating_sub(reserved)))
        };
        match (by_window, self.working_budget) {
            (0, Some(budget)) => budget,
            (at, Some(budget)) => at.min(budget),
            (at, None) => at,
        }
    }

    pub fn should_compact(&self, extra_tokens: i64) -> bool {
        self.has_usage
            && self.compact_at() > 0
            && self.input_tokens + self.output_tokens + extra_tokens >= self.compact_at()
    }

    pub fn view(&self) -> ContextBudgetView {
        ContextBudgetView {
            model: self.model.clone(),
            total_tokens: self.input_tokens,
            context_window: self.window(),
            max_output_tokens: self.max_output(),
            compact_at: self.compact_at(),
            cached_prompt_tokens: self.cached_prompt_tokens.filter(|_| self.has_usage),
        }
    }

    /// The environment the CLI starts with. The CLI protects tool-loop requests too; the wrapper
    /// additionally checks message boundaries. Its window has a 100K floor, so the percentage
    /// control is used to support gateways below that floor without disabling compaction.
    pub fn launch_env(&self) -> Vec<(String, String)> {
        let learned = self.learned_limit();
        let constrained = self.gateway || self.configured_window.is_some() || learned;
        let unconfirmed_gateway = self.gateway && self.configured_window.is_none() && !learned;
        // CLI metadata may be its native model table, not the gateway's capacity. Never relax
        // the initial gateway guard merely because that table arrives.
        let known = match self.window() {
            0 => 1_000_000,
            window => window,
        };
        let window = 100_000.max(known.min(if unconfirmed_gateway {
            100_000
        } else {
            1_000_000
        }));
        let requested = positive(self.env.get("CLAUDE_CODE_AUTO_COMPACT_WINDOW"));
        let actual_window = match requested {
            Some(requested) => window.min(100_000.max(requested)),
            None => window,
        };
        let threshold = match self.compact_at() {
            0 => actual_window * COMPACT_PERCENT / 100,
            at => at,
        };
        let override_percent =
            positive(self.env.get("CLAUDE_AUTOCOMPACT_PCT_OVERRIDE")).unwrap_or(100);
        let ratio = (threshold as f64 / actual_window as f64 * 100.0).floor() as i64;
        let percent = 1.max(COMPACT_PERCENT.min(ratio).min(override_percent));
        let mut env = Vec::new();
        if constrained {
            env.push((
                "CLAUDE_CODE_AUTO_COMPACT_WINDOW".to_owned(),
                actual_window.to_string(),
            ));
        }
        env.push((
            "CLAUDE_AUTOCOMPACT_PCT_OVERRIDE".to_owned(),
            percent.to_string(),
        ));
        if constrained {
            env.push((
                "CLAUDE_CODE_MAX_OUTPUT_TOKENS".to_owned(),
                self.max_output().to_string(),
            ));
        }
        env
    }
}

/// The last 2 MiB of a transcript as text, and whether the file was longer (so the first line is
/// probably a partial entry).
fn read_transcript_tail(path: &Path) -> std::io::Result<(String, bool)> {
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let start = size.saturating_sub(TRANSCRIPT_TAIL_BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok((String::from_utf8_lossy(&bytes).into_owned(), start > 0))
}

/// A conservative UTF-8 estimate for admission, not a claim of exact tokenization. Image bytes
/// are not text tokens; a fixed image allowance is reserved instead.
pub fn estimate_prompt_tokens(content: &str, attachments: &[Value]) -> i64 {
    content.len() as i64
        + attachments
            .iter()
            .map(|attachment| {
                if attachment.get("type").and_then(Value::as_str) == Some("image") {
                    4096
                } else {
                    attachment
                        .get("absolutePath")
                        .and_then(Value::as_str)
                        .map_or(0, |path| path.len() as i64)
                        + 2
                }
            })
            .sum::<i64>()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ERROR: &str = "API Error:400 This model's maximum context length is 126000 tokens. Your prompt contains at least 101011 input tokens.";

    #[test]
    fn native_budget_uses_the_configured_window_and_last_usage() {
        let dir = tempfile::tempdir().unwrap();
        let mut budget = ContextBudget::native(
            "model-x",
            "https://gateway.example/v1",
            dir.path(),
            Some(100_000),
        );
        assert_eq!(budget.window(), 100_000);
        assert!(!budget.should_compact(0), "no usage yet");
        budget.input_tokens = 70_000;
        budget.output_tokens = 1_000;
        budget.has_usage = true;
        assert_eq!(budget.compact_at(), 75_000);
        assert!(budget.should_compact(4_000));
        assert!(!budget.should_compact(0));
        let unknown =
            ContextBudget::native("model-x", "https://gateway.example/v1", dir.path(), None);
        assert_eq!(unknown.window(), 0);
        assert_eq!(unknown.compact_at(), 0);
        assert!(!unknown.should_compact(1_000_000_000));
    }

    #[test]
    fn native_budget_learns_an_error_limit_into_its_own_scope() {
        let dir = tempfile::tempdir().unwrap();
        let mut budget =
            ContextBudget::native("model-x", "https://gateway.example/v1", dir.path(), None);
        budget.learn_error(ERROR);
        assert_eq!(budget.window(), 126_000);
        assert_eq!(budget.input_tokens, 101_011);
        assert!(budget.has_usage);
    }

    #[test]
    fn native_budget_does_not_count_the_whole_next_request_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut budget = ContextBudget::native(
            "model-x",
            "https://gateway.example/v1",
            dir.path(),
            Some(128_000),
        );
        budget.input_tokens = 50_000;
        budget.output_tokens = 1_000;
        budget.has_usage = true;
        assert_eq!(budget.compact_at(), 96_000);
        assert!(!budget.should_compact(0));
        assert!(budget.should_compact(45_000));
    }

    #[test]
    fn a_user_window_takes_priority_over_a_larger_learned_limit() {
        let dir = tempfile::tempdir().unwrap();
        let mut budget = ContextBudget::native(
            "model-x",
            "https://gateway.example/v1",
            dir.path(),
            Some(64_000),
        );
        budget.learn_error(ERROR);
        assert_eq!(budget.window(), 64_000);
        let mut learned =
            ContextBudget::native("model-x", "https://gateway.example/v1", dir.path(), None);
        learned.learn_error(ERROR);
        assert_eq!(learned.window(), 126_000);
    }

    fn gateway_settings() -> Map<String, Value> {
        record(Some(&json!({ "env": {
            "ANTHROPIC_BASE_URL": "https://gateway.example",
            "ANTHROPIC_API_KEY": "DO-NOT-PERSIST"
        } })))
    }

    fn budget(settings: &Map<String, Value>, model: Option<&str>, home: &Path) -> ContextBudget {
        ContextBudget::new(settings, &Env::new(), model, home)
    }

    async fn wait_for_cache(dir: &Path) -> String {
        let folder = dir.join("context-limits");
        for _ in 0..200 {
            if let Ok(entries) = std::fs::read_dir(&folder) {
                let files: Vec<_> = entries
                    .filter_map(Result::ok)
                    .filter(|e| e.file_name().to_string_lossy().ends_with(".json"))
                    .collect();
                if let Some(file) = files.first() {
                    if let Ok(text) = std::fs::read_to_string(file.path()) {
                        if text.contains("126000") {
                            assert_eq!(files.len(), 1);
                            return text;
                        }
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        panic!("the learned limit was never persisted");
    }

    // --- persistence across restarts ---------------------------------------------------------

    #[tokio::test]
    async fn persists_only_numeric_model_limits_under_a_hashed_scope_and_isolates_models_and_gateways(
    ) {
        let home = tempfile::tempdir().unwrap();
        let settings = gateway_settings();
        let mut first = budget(&settings, Some("custom-model"), home.path());
        first.learn_error(ERROR);
        let raw = wait_for_cache(home.path()).await;
        assert!(!raw.contains("DO-NOT-PERSIST"));
        assert!(!raw.contains("custom-model"));
        assert!(!raw.contains("gateway.example"));

        let mut restored = budget(&settings, Some("custom-model"), home.path());
        restored.load(None).await;
        assert_eq!(restored.window(), 126000);

        let mut another_model = budget(&settings, Some("another-model"), home.path());
        another_model.load(None).await;
        assert_eq!(another_model.window(), 0);

        let other_gateway = record(Some(
            &json!({ "env": { "ANTHROPIC_BASE_URL": "https://other.example" } }),
        ));
        let mut another_gateway = budget(&other_gateway, Some("custom-model"), home.path());
        another_gateway.load(None).await;
        assert_eq!(another_gateway.window(), 0);
    }

    #[tokio::test]
    async fn restores_last_main_agent_usage_from_a_transcript_while_preserving_the_file() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("sessions");
        std::fs::create_dir_all(&folder).unwrap();
        let rows = [
            json!({ "type": "assistant", "message": { "model": "custom-model",
                "usage": { "input_tokens": 1000, "cache_read_input_tokens": 90000, "output_tokens": 300 } } }),
            json!({ "type": "assistant", "isSidechain": true,
                "message": { "model": "small-model", "usage": { "input_tokens": 5 } } }),
            json!({ "type": "assistant", "isApiErrorMessage": true,
                "message": { "model": "<synthetic>", "content": [{ "type": "text", "text": ERROR }],
                    "usage": { "input_tokens": 0 } } }),
        ];
        let transcript = rows
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let file = folder.join("session.jsonl");
        std::fs::write(&file, &transcript).unwrap();

        let mut restored = budget(&gateway_settings(), None, home.path());
        restored.load(Some(("session", folder.as_path()))).await;
        assert_eq!(restored.model, "custom-model");
        assert_eq!(restored.input_tokens, 101011);
        assert_eq!(restored.window(), 126000);
        assert!(restored.should_compact(0));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), transcript);
        // Wait for the learned limit's asynchronous atomic write before cleanup.
        wait_for_cache(home.path()).await;
    }

    #[tokio::test]
    async fn does_not_reuse_pre_compact_token_counts_or_treat_output_capability_as_a_reservation() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("sessions");
        std::fs::create_dir_all(&folder).unwrap();
        let rows = [
            json!({ "type": "assistant", "message": { "model": "model", "usage": { "input_tokens": 190000 } } }),
            json!({ "type": "system", "subtype": "compact_boundary", "compactMetadata": { "preTokens": 190000 } }),
        ];
        std::fs::write(
            folder.join("compacted.jsonl"),
            rows.iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n")
                + "\n",
        )
        .unwrap();
        let mut restored = budget(&Map::new(), None, home.path());
        restored.load(Some(("compacted", folder.as_path()))).await;
        assert!(!restored.has_usage);
        restored.observe(&json!({ "type": "result", "modelUsage": {
            "model": { "contextWindow": 200000, "maxOutputTokens": 128000 } } }));
        assert_eq!(restored.max_output(), 32000);
    }

    #[tokio::test]
    async fn a_session_id_that_is_not_a_plain_token_is_never_opened() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("sessions");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            home.path().join("outside.jsonl"),
            json!({ "type": "assistant", "message": { "model": "m", "usage": { "input_tokens": 5 } } }).to_string(),
        )
        .unwrap();
        let mut restored = budget(&Map::new(), None, home.path());
        restored.load(Some(("../outside", folder.as_path()))).await;
        assert!(!restored.has_usage);
    }

    // --- modelNames ----------------------------------------------------------------------------

    #[test]
    fn model_names_is_the_model_itself_once_the_model_is_named() {
        let home = Path::new("/h");
        assert_eq!(
            budget(&Map::new(), Some("glm-5.3-flash"), home).model_names(),
            ["glm-5.3-flash"]
        );
        let settings = record(Some(
            &json!({ "env": { "ANTHROPIC_MODEL": "glm-5.3-flash" } }),
        ));
        assert_eq!(
            budget(&settings, None, home).model_names(),
            ["glm-5.3-flash"]
        );
    }

    #[test]
    fn model_names_adds_what_the_env_maps_an_alias_or_the_default_to() {
        let settings = record(Some(&json!({ "env": {
            "ANTHROPIC_DEFAULT_SONNET_MODEL": "glm-5.3-flash",
            "ANTHROPIC_DEFAULT_OPUS_MODEL": "glm-5.3" } })));
        let home = Path::new("/h");
        assert_eq!(
            budget(&settings, Some("sonnet"), home).model_names(),
            ["sonnet", "glm-5.3-flash"]
        );
        assert_eq!(
            budget(&settings, None, home).model_names(),
            ["default", "glm-5.3", "glm-5.3-flash"]
        );
    }

    // --- the numbers ---------------------------------------------------------------------------

    #[test]
    fn reads_the_limit_a_provider_error_states() {
        assert_eq!(context_limit_from_error(ERROR), Some(126000));
        assert_eq!(
            context_limit_from_error("The context window of 200,000 tokens was exceeded"),
            Some(200000)
        );
        assert_eq!(
            context_limit_from_error("prompt is too long: 208310 tokens > 200000 maximum"),
            Some(200000)
        );
        assert_eq!(
            context_limit_from_error("maximum of 128000 tokens"),
            Some(128000)
        );
        assert_eq!(context_limit_from_error("rate limit exceeded"), None);
    }

    #[test]
    fn the_smallest_known_window_wins_and_the_view_is_the_push_payload() {
        let home = Path::new("/h");
        let mut b = budget(&Map::new(), Some("m"), home);
        assert_eq!(b.window(), 0);
        assert_eq!(b.compact_at(), 0);
        b.observe(&json!({ "type": "result", "modelUsage": { "m": { "contextWindow": 200000 } } }));
        assert_eq!(b.window(), 200000);
        b.observe(&json!({ "type": "assistant", "message": { "model": "m",
            "usage": { "input_tokens": 1000, "cache_read_input_tokens": 500, "output_tokens": 40 } } }));
        let view = b.view();
        assert_eq!(view.total_tokens, 1500);
        assert_eq!(view.context_window, 200000);
        assert_eq!(view.max_output_tokens, 32000);
        assert_eq!(view.compact_at, 150000);
        let payload = serde_json::to_string(&view.to_payload()).unwrap();
        assert_eq!(
            payload,
            r#"{"model":"m","totalTokens":1500,"contextWindow":200000,"maxOutputTokens":32000,"compactAt":150000}"#
        );
    }

    #[test]
    fn a_native_budget_ranks_a_gateways_limits_below_the_user_and_a_learned_limit() {
        let dir = tempfile::tempdir().unwrap();
        let native = |configured| {
            ContextBudget::native(
                "model-x",
                "https://gateway.example/v1",
                dir.path(),
                configured,
            )
        };
        let mut reported = native(None);
        assert_eq!(reported.view().context_window, 0);
        assert!(reported.report_limits(Some(1_000_000), Some(128_000)));
        assert!(!reported.report_limits(Some(1_000_000), Some(128_000)));
        assert_eq!(reported.window(), 1_000_000);
        assert_eq!(reported.compact_at(), 750_000);
        assert!(reported.report_limits(None, None));
        assert_eq!(reported.window(), 0);

        let mut mine = native(Some(4000));
        mine.report_limits(Some(1_000_000), None);
        assert_eq!(mine.window(), 4000);

        let mut learned = native(None);
        learned.report_limits(Some(1_000_000), None);
        learned.learn_error("maximum context length is 126000 tokens");
        assert_eq!(learned.window(), 126_000);
    }

    #[test]
    fn a_working_budget_brings_the_summary_forward_and_holds_without_a_window() {
        let dir = tempfile::tempdir().unwrap();
        let mut budget =
            ContextBudget::native("model-x", "https://gateway.example/v1", dir.path(), None);
        budget.report_limits(Some(1_000_000), None);
        budget.set_working_budget(Some(200_000));
        assert_eq!(budget.compact_at(), 200_000);
        assert_eq!(budget.view().context_window, 1_000_000);
        // A small window's own point comes first.
        let mut small = ContextBudget::native(
            "model-x",
            "https://gateway.example/v1",
            dir.path(),
            Some(128_000),
        );
        small.set_working_budget(Some(200_000));
        assert_eq!(small.compact_at(), 96_000);
        // An unknown window still summarizes at the budget the user chose.
        let mut unknown =
            ContextBudget::native("model-x", "https://gateway.example/v1", dir.path(), None);
        assert_eq!(unknown.compact_at(), 0);
        unknown.set_working_budget(Some(150_000));
        assert_eq!(unknown.compact_at(), 150_000);
        unknown.input_tokens = 149_000;
        unknown.has_usage = true;
        assert!(!unknown.should_compact(0));
        assert!(unknown.should_compact(1_000));
        unknown.set_working_budget(None);
        assert_eq!(unknown.compact_at(), 0);
    }

    #[test]
    fn the_cache_share_shows_only_beside_a_usage_that_reported_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut budget =
            ContextBudget::native("model-x", "https://gateway.example/v1", dir.path(), None);
        budget.cached_prompt_tokens = Some(80);
        // Without a usage the number describes nothing.
        assert_eq!(budget.view().cached_prompt_tokens, None);
        budget.input_tokens = 100;
        budget.has_usage = true;
        let payload = budget.view().to_payload();
        assert_eq!(payload["cachedPromptTokens"], 80);
        budget.learn_error(ERROR);
        let payload = budget.view().to_payload();
        assert!(!payload.contains_key("cachedPromptTokens"), "{payload:?}");
    }

    #[test]
    fn subagent_events_and_synthetic_models_do_not_move_the_budget() {
        let mut b = budget(&Map::new(), Some("m"), Path::new("/h"));
        b.observe(&json!({ "type": "assistant", "parent_tool_use_id": "t",
            "message": { "model": "sub", "usage": { "input_tokens": 9 } } }));
        b.observe(&json!({ "type": "assistant", "error": "x",
            "message": { "model": "sub", "usage": { "input_tokens": 9 } } }));
        b.observe(&json!({ "type": "assistant", "message": { "model": "<synthetic>" } }));
        assert_eq!(b.model, "m");
        assert!(!b.has_usage);
    }

    #[test]
    fn a_gateway_without_a_confirmed_window_launches_with_a_conservative_guard() {
        let home = Path::new("/h");
        let b = budget(&gateway_settings(), Some("m"), home);
        let env: HashMap<_, _> = b.launch_env().into_iter().collect();
        assert_eq!(env["CLAUDE_CODE_AUTO_COMPACT_WINDOW"], "100000");
        assert_eq!(env["CLAUDE_CODE_MAX_OUTPUT_TOKENS"], "8192");
        assert_eq!(env["CLAUDE_AUTOCOMPACT_PCT_OVERRIDE"], "75");

        // The plain Anthropic API is not a gateway: only the percentage is passed.
        let direct = record(Some(
            &json!({ "env": { "ANTHROPIC_BASE_URL": "https://api.anthropic.com/" } }),
        ));
        let env = budget(&direct, Some("m"), home).launch_env();
        assert_eq!(
            env,
            [(
                "CLAUDE_AUTOCOMPACT_PCT_OVERRIDE".to_owned(),
                "75".to_owned()
            )]
        );
    }

    #[test]
    fn a_configured_window_and_output_budget_are_respected() {
        let settings = record(Some(&json!({ "env": {
            "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "64,000", "CLAUDE_CODE_MAX_OUTPUT_TOKENS": 4000 } })));
        let b = budget(&settings, Some("m"), Path::new("/h"));
        assert_eq!(b.window(), 64000);
        assert_eq!(b.max_output(), 4000);
        let env: HashMap<_, _> = b.launch_env().into_iter().collect();
        assert_eq!(env["CLAUDE_CODE_MAX_OUTPUT_TOKENS"], "4000");
        // 64000 * 75% = 48000 of a 100000 floor window.
        assert_eq!(env["CLAUDE_AUTOCOMPACT_PCT_OVERRIDE"], "48");
    }

    #[test]
    fn changing_the_model_forgets_the_usage_of_the_old_one() {
        let mut b = budget(&Map::new(), Some("a"), Path::new("/h"));
        b.observe(&json!({ "type": "assistant", "message": { "model": "a", "usage": { "input_tokens": 70 } } }));
        assert!(b.has_usage);
        b.set_model("a");
        assert!(b.has_usage);
        b.set_model("b");
        assert!(!b.has_usage);
        assert_eq!(b.input_tokens, 0);
    }

    #[test]
    fn a_new_configuration_has_a_new_key() {
        let home = Path::new("/h");
        let a = budget(&Map::new(), None, home);
        let b = budget(&gateway_settings(), None, home);
        assert_ne!(a.configuration_key, b.configuration_key);
        assert_eq!(
            a.configuration_key,
            budget(&Map::new(), None, home).configuration_key
        );
    }

    #[test]
    fn estimates_a_prompt_in_bytes_with_a_fixed_image_allowance() {
        let attachments = vec![
            json!({ "type": "image", "fileName": "a.png" }),
            json!({ "type": "file", "absolutePath": "/p/a.ts" }),
        ];
        assert_eq!(
            estimate_prompt_tokens("héllo", &attachments),
            6 + 4096 + 7 + 2
        );
    }
}
