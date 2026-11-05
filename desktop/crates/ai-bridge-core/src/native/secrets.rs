//! The `request_secret` tool: a value the user types into a masked card instead of pasting it into
//! the chat, where it would go into the journal and to the gateway.
//!
//! The value lives only in the running run's memory ([`Vault`]). The model gets a one-time reference
//! and the name of an environment variable; the reference is resolved only into the environment of
//! one `run_command`. The value never enters a journal record, a tool result, a provider request or
//! a log, and every command's output is scrubbed of it before it is saved, journaled or shown.
//!
//! This protects an honest flow. It does not stop an injected or misbehaving agent: a command the
//! agent writes can read the variable and send it anywhere, or encode it past the scrubbing, which
//! only knows the literal value. What the user approves is that one command, on its own card, with
//! the variable named on it.

use super::{cancelled, hooks, lock, oneshot, store, Decision, NativeRuntime, Pending, Run};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// A value too long to be a token is a paste gone wrong, and Windows caps one variable near 32 KiB.
const MAX_VALUE_BYTES: usize = 16 * 1024;
/// A cap on what one run may hold, so a runaway loop of cards cannot grow the scrub list for ever.
const MAX_SECRETS: usize = 32;
const MAX_REASON_CHARS: usize = 500;
/// What stands where a value was. Fixed, so it says nothing about the value's length or shape.
pub(crate) const REPLACEMENT: &str = "[secret hidden]";

/// A value the user typed. Deliberately not `Serialize`, and its `Debug` never shows it.
#[derive(Clone)]
pub(crate) struct SecretValue(String);

impl SecretValue {
    /// Check what the card sent. The error names the rule and never repeats the value.
    pub(crate) fn new(value: String) -> Result<SecretValue, String> {
        if value.is_empty() {
            return Err("Enter a value, or cancel the request.".into());
        }
        if value.len() > MAX_VALUE_BYTES || value.contains('\0') {
            return Err(format!(
                "The value must be at most {MAX_VALUE_BYTES} bytes and contain no NUL."
            ));
        }
        Ok(SecretValue(value))
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for SecretValue {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SecretValue(hidden)")
    }
}

/// Variables a value must not replace: what every command needs to start at all, and what loads
/// code into it. The user would be typing these, but they should not have to read the reason why
/// their next command broke.
fn reserved_variable(name: &str) -> bool {
    const RESERVED: &[&str] = &[
        "PATH",
        "PATHEXT",
        "SYSTEMROOT",
        "WINDIR",
        "COMSPEC",
        "TEMP",
        "TMP",
        "TMPDIR",
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "BASH_ENV",
        "ENV",
        "NODE_OPTIONS",
        "PYTHONPATH",
        "PSMODULEANALYSISCACHEPATH",
    ];
    RESERVED.contains(&name) || name.starts_with("LD_") || name.starts_with("DYLD_")
}

/// The `request_secret` arguments: the variable to fill and why it is needed.
fn parse_request(args: &Value) -> Result<(String, String), String> {
    let object = args.as_object().ok_or("Tool arguments must be an object")?;
    if let Some(key) = object.keys().find(|key| *key != "name" && *key != "reason") {
        return Err(format!(
            "Unknown tool argument `{key}` for request_secret. Its arguments are: name, reason."
        ));
    }
    let name = args["name"].as_str().ok_or("name must be a string")?;
    let reason = args["reason"].as_str().ok_or("reason must be a string")?;
    let mut bytes = name.bytes();
    let well_formed = name.len() <= 64
        && bytes
            .next()
            .is_some_and(|b| b.is_ascii_uppercase() || b == b'_')
        && bytes.all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    if !well_formed {
        return Err(
            "name must be an environment variable name in capitals, such as GITHUB_TOKEN.".into(),
        );
    }
    if reserved_variable(name) {
        return Err(format!(
            "{name} cannot hold a secret: commands depend on its own value. Use another name."
        ));
    }
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > MAX_REASON_CHARS {
        return Err(format!(
            "reason must say in 1-{MAX_REASON_CHARS} characters why the secret is needed."
        ));
    }
    Ok((name.to_owned(), reason.to_owned()))
}

struct Entry {
    variable: String,
    value: SecretValue,
    used: bool,
}

/// The run's secrets. Dropped with the run; nothing here is ever written anywhere.
#[derive(Default)]
pub(crate) struct Vault {
    entries: Mutex<HashMap<String, Entry>>,
}

impl Vault {
    /// Keep a value and return the reference the model will see.
    fn store(&self, variable: &str, value: SecretValue) -> Result<String, String> {
        let mut entries = lock(&self.entries);
        if entries.len() >= MAX_SECRETS {
            return Err(format!(
                "At most {MAX_SECRETS} secrets may be requested in one turn."
            ));
        }
        let reference = format!("secret:{}", uuid::Uuid::new_v4());
        entries.insert(
            reference.clone(),
            Entry {
                variable: variable.to_owned(),
                value,
                used: false,
            },
        );
        Ok(reference)
    }

    /// What these references put in one command's environment. Nothing is used up yet: the user may
    /// still decline that command.
    pub(crate) fn resolve(
        &self,
        references: &[String],
    ) -> Result<Vec<(String, SecretValue)>, String> {
        let entries = lock(&self.entries);
        references
            .iter()
            .map(|reference| {
                let entry = entries.get(reference).ok_or_else(|| {
                    format!(
                        "{reference} is not a secret of this turn. A reference lasts for one turn; call request_secret again."
                    )
                })?;
                if entry.used {
                    return Err(format!(
                        "{reference} was already used. A reference works for one command; call request_secret again, or read the variable more than once inside that one command."
                    ));
                }
                Ok((entry.variable.clone(), entry.value.clone()))
            })
            .collect()
    }

    /// The approved command is about to start: its references are spent.
    pub(crate) fn consume(&self, references: &[String]) {
        let mut entries = lock(&self.entries);
        for reference in references {
            if let Some(entry) = entries.get_mut(reference) {
                entry.used = true;
            }
        }
    }

    /// Every value of this run, spent or not, because a command can leave one in a file that a
    /// later command prints.
    pub(crate) fn needles(&self) -> Vec<Vec<u8>> {
        lock(&self.entries)
            .values()
            .map(|entry| entry.value.expose().as_bytes().to_vec())
            .collect()
    }
}

/// Replaces literal values in a stream read in pieces, so a value cut in two by a pipe read is
/// still found: the end of a piece that could be the start of a value waits for the next piece.
pub(crate) struct OutputScrubber {
    needles: Vec<Vec<u8>>,
    held: Vec<u8>,
}

impl OutputScrubber {
    /// `None` when this run holds no secret, which is every ordinary command: it pays for nothing.
    pub(crate) fn new(mut needles: Vec<Vec<u8>>) -> Option<OutputScrubber> {
        needles.retain(|needle| !needle.is_empty());
        if needles.is_empty() {
            return None;
        }
        // The longest first, so a value that begins with another is not left half visible.
        needles.sort_by_key(|needle| std::cmp::Reverse(needle.len()));
        Some(OutputScrubber {
            needles,
            held: Vec::new(),
        })
    }

    fn scan(&mut self, last: bool) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.held.len());
        let mut at = 0;
        'bytes: while at < self.held.len() {
            let rest = &self.held[at..];
            for needle in &self.needles {
                if rest.starts_with(needle) {
                    out.extend_from_slice(REPLACEMENT.as_bytes());
                    at += needle.len();
                    continue 'bytes;
                }
            }
            if !last && self.needles.iter().any(|needle| needle.starts_with(rest)) {
                break;
            }
            out.push(rest[0]);
            at += 1;
        }
        self.held.drain(..at);
        out
    }

    /// What of this piece is safe to pass on now.
    pub(crate) fn push(&mut self, chunk: &[u8]) -> Vec<u8> {
        self.held.extend_from_slice(chunk);
        self.scan(false)
    }

    /// The stream ended: nothing more can complete what waited.
    pub(crate) fn finish(&mut self) -> Vec<u8> {
        self.scan(true)
    }
}

/// The forms a value takes in the text of a journal record: as it is, and with the escaping JSON
/// gives it inside a string that holds JSON (a tool call's `arguments`).
pub(crate) fn journal_needles(value: &str) -> Vec<String> {
    let mut needles = vec![value.to_owned()];
    let encoded = Value::String(value.to_owned()).to_string();
    let escaped = &encoded[1..encoded.len() - 1];
    if escaped != value {
        needles.push(escaped.to_owned());
    }
    needles
}

fn scrub_text(text: &mut String, needles: &[String]) {
    for needle in needles {
        if text.contains(needle.as_str()) {
            *text = text.replace(needle.as_str(), REPLACEMENT);
        }
    }
}

/// Remove literal values from a record that is about to be journaled. The last line of defence: it
/// also catches what no command printed, such as `read_file` on a file a command wrote one into.
pub(crate) fn scrub_value(value: &mut Value, needles: &[String]) {
    match value {
        Value::String(text) => scrub_text(text, needles),
        Value::Array(items) => {
            for item in items {
                scrub_value(item, needles);
            }
        }
        Value::Object(object) => {
            for item in object.values_mut() {
                scrub_value(item, needles);
            }
        }
        _ => {}
    }
}

impl NativeRuntime {
    /// One `request_secret` call, from the card to the tool result. A user's answer is the only way
    /// a value reaches the run: there is no automatic path and no mode that skips the card.
    pub(super) async fn request_secret_call(
        self: &Arc<Self>,
        run: &Arc<Run>,
        journal: &Arc<Mutex<store::Journal>>,
        hook_context: &hooks::apply::HookContext<'_>,
        id: &str,
        args: &Value,
    ) -> Result<(), String> {
        const NAME: &str = "request_secret";
        let emit = |event: Value| self.emit(journal, &run.id, event, None);
        let not_started = |error: String| {
            emit(
                json!({"type":"tool_result","toolCallId":id,"name":NAME,"content":{"error":error},"isError":true,"outcome":"not_started"}),
            )
        };
        let (variable, reason) = match parse_request(args) {
            Ok(request) => request,
            Err(error) => return not_started(error),
        };
        // A delegated child answers through its parent's task control, which carries no value, and
        // plan mode cannot run the command a secret is for. Neither is offered the tool; this holds
        // if a model calls it anyway.
        if run.child.is_some() {
            return not_started(
                "A delegated task cannot request a secret. Report what is needed to the main chat."
                    .into(),
            );
        }
        if run.plan_mode() {
            return not_started("Plan mode permits read-only tools only".into());
        }
        let verdict = self.hook_pre_tool(hook_context, NAME, args, id).await;
        cancelled(run)?;
        if let Some(refusal) = hooks::apply::refusal(verdict, true) {
            return not_started(refusal);
        }
        emit(json!({"type":"tool_call","toolCallId":id,"name":NAME,"arguments":args}))?;
        let request = uuid::Uuid::new_v4().to_string();
        let (sender, receiver) = oneshot::channel::<Decision>();
        *lock(&run.pending) = Some(Pending {
            request: request.clone(),
            call: id.into(),
            sender,
            command: None,
            secret: true,
            saved: None,
        });
        emit(
            json!({"type":"permission_requested","requestId":request,"toolCallId":id,"name":NAME,"arguments":args,"preview":{"tool":NAME,"name":variable,"reason":reason}}),
        )?;
        let decision = tokio::select! {
            _ = super::provider::cancelled(&run.cancel) => None,
            decision = receiver => decision.ok(),
        };
        lock(&run.pending).take();
        let value = decision
            .filter(|answer| answer.approved)
            .and_then(|answer| answer.secret);
        emit(
            json!({"type":"permission_resolved","requestId":request,"toolCallId":id,"approved":value.is_some(),"cancelled":run.cancel.load(std::sync::atomic::Ordering::SeqCst)}),
        )?;
        let content = match value {
            None => json!({"error":"The user declined to provide this secret."}),
            Some(value) => {
                // Before anything else is written: from here on the journal cannot take this value.
                lock(journal).forbid(value.expose());
                match run.secrets.store(&variable, value) {
                    Ok(reference) => json!({
                        "status": "ok",
                        "reference": reference,
                        "variable": variable,
                        "usage": format!("Pass this reference in run_command's `secrets` argument. That one command then reads the value from the environment variable {variable}: $env:{variable} in PowerShell, %{variable}% in cmd, ${variable} in sh. Do not print it. The reference works for one command in this turn; you never see the value."),
                    }),
                    Err(error) => json!({"error": error}),
                }
            }
        };
        let is_error = content.get("error").is_some();
        let mut event = json!({"type":"tool_result","toolCallId":id,"name":NAME,"content":content,"isError":is_error});
        if is_error {
            event["outcome"] = json!("not_started");
        }
        emit(event)?;
        self.hook_post_tool(hook_context, NAME, args, id, &content)
            .await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scrubbed(needles: &[&str], chunks: &[&str]) -> String {
        let mut scrubber =
            OutputScrubber::new(needles.iter().map(|n| n.as_bytes().to_vec()).collect()).unwrap();
        let mut out = Vec::new();
        for chunk in chunks {
            out.extend(scrubber.push(chunk.as_bytes()));
        }
        out.extend(scrubber.finish());
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn a_value_is_scrubbed_wherever_the_reads_cut_it() {
        let hidden = format!("a {REPLACEMENT} b");
        assert_eq!(scrubbed(&["TOKEN"], &["a TOKEN b"]), hidden);
        assert_eq!(scrubbed(&["TOKEN"], &["a TO", "KEN b"]), hidden);
        for cut in 1.."a TOKEN b".len() {
            let (left, right) = "a TOKEN b".split_at(cut);
            assert_eq!(scrubbed(&["TOKEN"], &[left, right]), hidden, "cut at {cut}");
        }
        let bytes: Vec<String> = "a TOKEN b".chars().map(String::from).collect();
        let pieces: Vec<&str> = bytes.iter().map(String::as_str).collect();
        assert_eq!(scrubbed(&["TOKEN"], &pieces), hidden);
    }

    #[test]
    fn the_scrubber_keeps_everything_else_and_every_occurrence() {
        assert_eq!(scrubbed(&["TOKEN"], &["nothing here"]), "nothing here");
        assert_eq!(scrubbed(&["TOKEN"], &["TO"]), "TO");
        assert_eq!(
            scrubbed(&["TOKEN"], &["TOTOK", "EN"]),
            format!("TO{REPLACEMENT}")
        );
        assert_eq!(
            scrubbed(&["TOKEN"], &["TOKENTOKEN"]),
            format!("{REPLACEMENT}{REPLACEMENT}")
        );
        // A value that begins with another one does not leave its tail behind.
        assert_eq!(
            scrubbed(&["AB", "ABCD"], &["xABCDy"]),
            format!("x{REPLACEMENT}y")
        );
        assert!(OutputScrubber::new(vec![]).is_none());
        assert!(OutputScrubber::new(vec![vec![]]).is_none());
    }

    #[test]
    fn a_reference_works_for_one_command_of_its_own_turn() {
        let vault = Vault::default();
        let value = SecretValue::new("hunter2".into()).unwrap();
        let reference = vault.store("GH_TOKEN", value).unwrap();
        assert!(reference.starts_with("secret:"));
        assert!(!reference.contains("hunter2"));
        // Resolving twice is fine: a declined card uses nothing up.
        let references = [reference];
        for _ in 0..2 {
            let resolved = vault.resolve(&references).unwrap();
            assert_eq!(resolved[0].0, "GH_TOKEN");
            assert_eq!(resolved[0].1.expose(), "hunter2");
        }
        vault.consume(&references);
        let error = vault.resolve(&references).unwrap_err();
        assert!(error.contains("already used"), "{error}");
        assert!(!error.contains("hunter2"));
        assert!(vault
            .resolve(&["secret:unknown".to_owned()])
            .unwrap_err()
            .contains("request_secret again"));
        // A spent value is still scrubbed from what later commands print.
        assert_eq!(vault.needles(), vec![b"hunter2".to_vec()]);
    }

    #[test]
    fn a_secret_value_never_shows_itself() {
        let value = SecretValue::new("hunter2".into()).unwrap();
        assert_eq!(format!("{value:?}"), "SecretValue(hidden)");
        assert!(SecretValue::new(String::new()).is_err());
        let error = SecretValue::new("a\0hunter2".into()).unwrap_err();
        assert!(!error.contains("hunter2"));
        assert!(SecretValue::new("x".repeat(MAX_VALUE_BYTES + 1)).is_err());
    }

    #[test]
    fn a_request_names_a_usable_variable_and_a_reason() {
        let good = parse_request(&json!({"name":"GH_TOKEN","reason":" to publish "})).unwrap();
        assert_eq!(good, ("GH_TOKEN".to_owned(), "to publish".to_owned()));
        for bad in [
            json!({"name":"gh_token","reason":"x"}),
            json!({"name":"GH TOKEN","reason":"x"}),
            json!({"name":"1TOKEN","reason":"x"}),
            json!({"name":"","reason":"x"}),
            json!({"name":"A=B","reason":"x"}),
            json!({"name":"PATH","reason":"x"}),
            json!({"name":"LD_PRELOAD","reason":"x"}),
            json!({"name":"NODE_OPTIONS","reason":"x"}),
            json!({"name":"TOKEN","reason":""}),
            json!({"name":"TOKEN","reason":"   "}),
            json!({"name":"TOKEN"}),
            json!({"reason":"x"}),
            json!({"name":"TOKEN","reason":"x","value":"y"}),
            json!("TOKEN"),
        ] {
            assert!(parse_request(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_journal_record_loses_the_value_in_every_string_and_form() {
        let needles = journal_needles("a\"b");
        let mut record =
            json!({"text":"x a\"b y","nested":[{"arguments":"{\"k\":\"a\\\"b\"}"}],"n":1});
        scrub_value(&mut record, &needles);
        let text = record.to_string();
        assert!(!text.contains("a\\\"b"), "{text}");
        assert_eq!(record["n"], 1);
        assert_eq!(record["text"], format!("x {REPLACEMENT} y"));
    }
}
