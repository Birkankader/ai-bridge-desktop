//! Built-in agent turns with no window, for `ai-bridge-agent-tools run` and the `aib` command. Same
//! data folder, same journal and the same loop as a chat in the app; the differences are that nobody
//! can answer a card (see `NativeRuntime::set_unattended`), that the command line may say which tools
//! go without one, which are not offered, how many model requests a turn may make and what the model
//! is told besides ([`HeadlessPolicy`]), and that the chat's writer lock is held for the whole run, so
//! the app and this process never write one journal at the same time.
use super::{goal, mcp, policy, usage_report, Turn};
use crate::Services;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

/// What the model reads when a card it raised is declined.
const NOBODY_THERE: &str = "This is a headless run with no window, so nobody can approve this and it was declined. Do not ask again. Finish what you can without it, and say at the end what was left undone and why.";

/// Claude Code's names for its tools, so a command line written for `claude -p` reads here too.
/// Each stands for the built-in tools that do the same work.
const CLAUDE_NAMES: &[(&str, &[&str])] = &[
    ("Bash", &["run_command"]),
    ("Read", &["read_file"]),
    ("Write", &["write_file"]),
    ("Edit", &["edit_file", "apply_patch"]),
    ("MultiEdit", &["edit_file", "apply_patch"]),
    ("Grep", &["search_files", "search_code"]),
    ("Glob", &["list_files"]),
    ("LS", &["list_files"]),
    ("WebFetch", &["web_fetch"]),
    ("WebSearch", &["web_search"]),
    ("Task", &["delegate_task"]),
    ("TodoWrite", &["update_plan"]),
];

/// The tools whose entry may name a command in parentheses.
const COMMAND_TOOLS: &[&str] = &["run_command", "start_process"];

/// The command of a `run_command(git diff:*)` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandWords {
    /// Plain words, read as a saved permission rule's prefix is.
    pub words: String,
    /// The command must be these words and no more (no `:*` or `*` at the end).
    pub exact: bool,
}

/// One entry of `--allowed-tools` or `--disallowed-tools`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolPattern {
    /// What the user typed, for the journal and the messages.
    pub text: String,
    /// The tool names it stands for: one, or several for a Claude Code name such as `Edit`. An MCP
    /// tool is named `mcp__<server>__<tool>`, and `mcp__<server>` names all of a server's tools.
    pub names: Vec<String>,
    pub command: Option<CommandWords>,
}

impl ToolPattern {
    fn names_any(&self, names: &[&str]) -> bool {
        self.names.iter().any(|name| names.contains(&name.as_str()))
    }
}

/// A list as `claude --allowedTools` reads one: entries apart by commas or spaces, except inside
/// parentheses, where a command has its spaces.
fn split_list(text: &str) -> Result<Vec<String>, String> {
    let mut items = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    for c in text.chars() {
        match c {
            '(' => {
                depth += 1;
                current.push(c);
            }
            ')' => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| format!("`{text}` closes a parenthesis it did not open."))?;
                current.push(c);
            }
            c if depth == 0 && (c == ',' || c.is_whitespace()) => {
                if !current.trim().is_empty() {
                    items.push(current.trim().to_owned());
                }
                current.clear();
            }
            c => current.push(c),
        }
    }
    if depth != 0 {
        return Err(format!("`{text}` leaves a parenthesis open."));
    }
    if !current.trim().is_empty() {
        items.push(current.trim().to_owned());
    }
    Ok(items)
}

fn parse_pattern(item: &str, allow: bool) -> Result<ToolPattern, String> {
    let (name, inner) = match item.find('(') {
        Some(open) => {
            let inner = item[open + 1..]
                .strip_suffix(')')
                .ok_or_else(|| format!("`{item}`: nothing may follow the closing parenthesis."))?;
            (&item[..open], Some(inner.trim()))
        }
        None => (item, None),
    };
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(format!("`{item}` is not a tool name."));
    }
    let names: Vec<String> = CLAUDE_NAMES
        .iter()
        .find(|(alias, _)| *alias == name)
        .map(|(_, names)| names.iter().map(|name| (*name).to_owned()).collect())
        .unwrap_or_else(|| vec![name.to_owned()]);
    let command = match inner {
        None => None,
        Some(inner) => {
            if !names
                .iter()
                .all(|name| COMMAND_TOOLS.contains(&name.as_str()))
            {
                return Err(format!(
                    "`{item}`: only run_command and start_process take a command in parentheses."
                ));
            }
            let (words, exact) = match inner.strip_suffix(":*").or_else(|| inner.strip_suffix('*'))
            {
                Some(prefix) => (prefix.trim(), false),
                None => (inner, true),
            };
            if policy::prefix_words(words).is_none_or(|words| words.is_empty()) {
                return Err(format!(
                    "`{item}`: the command must be plain words, with no quotes or shell characters."
                ));
            }
            if allow {
                if let Some(refusal) = policy::rule_prefix_refusal(words) {
                    return Err(format!("`{item}`: {refusal}"));
                }
            }
            Some(CommandWords {
                words: words.to_owned(),
                exact,
            })
        }
    };
    Ok(ToolPattern {
        text: item.to_owned(),
        names,
        command,
    })
}

/// The entries of one `--allowed-tools` (`allow`) or `--disallowed-tools` value: tool names, Claude
/// Code's names for them, `mcp__<server>` for a whole server, and `run_command(<words>:*)` for the
/// commands that start with those words (without `:*`, exactly those words).
pub fn parse_tool_list(text: &str, allow: bool) -> Result<Vec<ToolPattern>, String> {
    split_list(text)?
        .iter()
        .map(|item| parse_pattern(item, allow))
        .collect()
}

/// What a console run's command line asks of every turn in its process, children included. Set once,
/// before the first turn ([`super::NativeRuntime::set_headless_policy`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeadlessPolicy {
    /// Calls that run without a card, which would otherwise be declined.
    pub allowed_tools: Vec<ToolPattern>,
    /// Tools the model is not offered, and commands that are refused before any card.
    pub disallowed_tools: Vec<ToolPattern>,
    /// How many model requests a turn may make; the turn ends as `budget_exhausted` past it.
    pub max_turns: Option<u64>,
    /// Text the model reads after its system prompt, in every request of a root turn.
    pub append_system_prompt: Option<String>,
    /// The longest wait, in seconds, a turn sits out when the provider asks to be asked again
    /// later (a 429's `Retry-After`). A provider that asks for longer ends the turn with its own
    /// words, so a process another program runs does not hold a gateway that is out of quota.
    pub max_wait: Option<u64>,
    /// The project's AGENTS.md and CLAUDE.md are not given to the model as instructions, for a run
    /// over files whose author must not steer it (the review of a pull request).
    pub no_project_rules: bool,
}

impl HeadlessPolicy {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What `turn_started` records of the command line: the entries as typed, nothing derived.
    pub(crate) fn journaled(&self) -> Value {
        let texts = |patterns: &[ToolPattern]| {
            patterns
                .iter()
                .map(|pattern| pattern.text.clone())
                .collect::<Vec<_>>()
        };
        let mut value = json!({});
        if !self.allowed_tools.is_empty() {
            value["allowedTools"] = json!(texts(&self.allowed_tools));
        }
        if !self.disallowed_tools.is_empty() {
            value["disallowedTools"] = json!(texts(&self.disallowed_tools));
        }
        if let Some(max) = self.max_turns {
            value["maxTurns"] = json!(max);
        }
        if let Some(text) = &self.append_system_prompt {
            value["appendSystemPrompt"] = json!(text);
        }
        if let Some(seconds) = self.max_wait {
            value["maxWait"] = json!(seconds);
        }
        if self.no_project_rules {
            value["noProjectRules"] = json!(true);
        }
        value
    }

    /// The entry that lets this call run without a card. `names` are what the call is known by (an
    /// MCP tool by three names); `command` is a command tool's text and shell.
    pub(crate) fn allowing(
        &self,
        names: &[&str],
        command: Option<(&str, &str)>,
    ) -> Option<&ToolPattern> {
        self.allowed_tools.iter().find(|pattern| {
            pattern.names_any(names)
                && match (&pattern.command, command) {
                    (None, _) => true,
                    (Some(words), Some((text, shell))) => {
                        policy::command_allowed(&words.words, words.exact, text, shell)
                    }
                    (Some(_), None) => false,
                }
        })
    }

    /// The `--disallowed-tools` entry that refuses this command. Like a deny rule it reads loosely
    /// and refuses every command that starts with its words, or hides them behind a launcher.
    pub(crate) fn refusing_command(
        &self,
        name: &str,
        text: &str,
        shell: &str,
    ) -> Option<&ToolPattern> {
        self.disallowed_tools.iter().find(|pattern| {
            pattern.names_any(&[name])
                && pattern
                    .command
                    .as_ref()
                    .is_some_and(|words| policy::deny_matches(&words.words, text, shell))
        })
    }

    /// Takes the tools `--disallowed-tools` names whole out of what the model is offered.
    pub(crate) fn narrow(&self, snapshot: &mut mcp::ToolsetSnapshot) {
        let whole: Vec<&ToolPattern> = self
            .disallowed_tools
            .iter()
            .filter(|pattern| pattern.command.is_none())
            .collect();
        if whole.is_empty() {
            return;
        }
        let refused = |names: &[&str]| whole.iter().any(|pattern| pattern.names_any(names));
        let mut removed = HashSet::new();
        snapshot.routes.retain(|name, route| {
            let server = format!("mcp__{}", route.server.name);
            let keep = !refused(&[name.as_str(), &route.hook_name(), &server]);
            if !keep {
                removed.insert(name.clone());
            }
            keep
        });
        snapshot.definitions.retain(|definition| {
            definition["function"]["name"]
                .as_str()
                .is_some_and(|name| !refused(&[name]) && !removed.contains(name))
        });
        if let Some(catalogue) = &mut snapshot.code_mode {
            catalogue.retain(|_, tool| !removed.contains(&tool.model));
        }
        // The Jira and Bitbucket tools behind `atlassian_run`, which then names only the rest.
        let before = snapshot.hidden.len();
        snapshot.hidden.retain(|definition| {
            definition["function"]["name"]
                .as_str()
                .is_some_and(|name| !refused(&[name]))
        });
        if snapshot.hidden.len() != before {
            let fresh = crate::atlassian::agent_tools::surface(&snapshot.hidden);
            snapshot.definitions.retain_mut(|definition| {
                let name = definition["function"]["name"].as_str().unwrap_or_default();
                if !crate::atlassian::agent_tools::is_surface(name) {
                    return true;
                }
                match fresh.iter().find(|tool| tool["function"]["name"] == name) {
                    Some(tool) => {
                        *definition = tool.clone();
                        true
                    }
                    None => false,
                }
            });
        }
        snapshot.seal();
    }

    /// The entries that name no tool this toolset has, as typed.
    pub(crate) fn unknown(&self, snapshot: &mcp::ToolsetSnapshot) -> Vec<String> {
        let mut known: HashSet<String> = snapshot
            .definitions
            .iter()
            .filter_map(|definition| definition["function"]["name"].as_str().map(str::to_owned))
            .collect();
        for (name, route) in &snapshot.routes {
            known.insert(name.clone());
            known.insert(route.hook_name());
            known.insert(format!("mcp__{}", route.server.name));
        }
        if let Some(catalogue) = &snapshot.code_mode {
            known.extend(catalogue.keys().cloned());
        }
        known.extend(
            snapshot.hidden.iter().filter_map(|definition| {
                definition["function"]["name"].as_str().map(str::to_owned)
            }),
        );
        self.allowed_tools
            .iter()
            .chain(&self.disallowed_tools)
            .filter(|pattern| !pattern.names.iter().any(|name| known.contains(name)))
            .map(|pattern| pattern.text.clone())
            .collect()
    }

    /// What a root turn's requests carry behind the history: which calls go without a card, so the
    /// model does not spend steps on ones that will be declined, and the user's own text.
    pub(crate) fn system_messages(&self) -> Vec<Value> {
        let mut messages = Vec::new();
        if !self.allowed_tools.is_empty() {
            let list = self
                .allowed_tools
                .iter()
                .map(|pattern| pattern.text.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            messages.push(json!({"role":"system","content":format!("This run comes from a console with nobody at the screen. These calls run without approval: {list}. Anything else that needs approval is declined.")}));
        }
        if let Some(text) = &self.append_system_prompt {
            messages.push(json!({"role":"system","content":text}));
        }
        messages
    }
}

pub struct HeadlessTurn {
    pub cwd: String,
    pub session: String,
    /// The chat already exists; a new one that fails before its first record leaves nothing behind.
    pub resume: bool,
    pub mode: Option<String>,
    pub prompt: String,
    /// A provider profile, by id or by name, for this chat from now on (`--profile`).
    pub profile: Option<String>,
    /// A model for this chat from now on (`--model`), of `profile` or of the chat's own profile.
    pub model: Option<String>,
    /// What the command line asks of this process's turns. The first turn's is kept.
    pub policy: HeadlessPolicy,
}

#[derive(Debug, PartialEq, Eq)]
pub enum HeadlessError {
    /// The command line asked for something that cannot be: a chat that is not there.
    Usage(String),
    /// The turn could not run, or it stopped with an error.
    Failed(String),
}

impl Services {
    /// Runs one turn in the chat of `task` and answers how it went ([`turn_summary`]; its `status` is
    /// how the turn ended). The events reach the window `connection` through the sink, like those of
    /// any other chat.
    pub async fn run_headless(
        &self,
        connection: &str,
        task: HeadlessTurn,
    ) -> Result<Value, HeadlessError> {
        use HeadlessError::{Failed, Usage};
        let HeadlessTurn {
            cwd,
            session,
            resume,
            mode,
            prompt,
            profile,
            model,
            policy,
        } = task;
        let store = &self.native.store;
        if resume && !store.exists(&cwd, &session) {
            return Err(Usage(format!("No built-in chat {session} in this folder.")));
        }
        store.directory(&cwd, &session).map_err(Usage)?;
        let choice = self
            .headless_model_choice(&cwd, &session, profile.as_deref(), model.as_deref())
            .map_err(Usage)?;
        self.native.set_unattended(NOBODY_THERE);
        self.native.set_headless_policy(policy);
        let writer = store.hold(&cwd, &session).map_err(Failed)?;
        let result = async {
            if resume {
                store.ensure_root(&cwd, &session)?;
                let records = store.read(&cwd, &session)?;
                if goal::current(&records).is_some_and(|goal| goal.working()) {
                    return Err("This chat is working on a goal, and the app goes on with it by itself. Pause or clear the goal first.".to_owned());
                }
            }
            // As the composer's model picker does: the chat keeps this choice afterwards.
            if let Some((profile, model)) = &choice {
                self.native.set_model(&cwd, &session, profile, model)?;
            }
            let roots = self.roots_of(&cwd, &session).await?;
            self.connections.add(connection);
            self.sessions.subscribe(connection, &session, Some(&cwd));
            let turn = Turn {
                session_id: session.clone(),
                working_dir: cwd.clone(),
                content: prompt,
                attachments: vec![],
                message_id: uuid::Uuid::new_v4().to_string(),
                mode,
                roots,
                operation: None,
                goal: None,
                origin: None,
            };
            self.native.execute(turn, "headless").await?;
            Ok(turn_summary(&store.read(&cwd, &session)?))
        }
        .await;
        drop(writer);
        if result.is_err() && !resume {
            remove_if_never_started(store.directory(&cwd, &session).ok().as_deref());
        }
        result.map_err(Failed)
    }

    /// The built-in chat of `cwd` that was written last, for `--continue`. A delegated child is not
    /// one of the folder's chats.
    pub fn latest_native_chat(&self, cwd: &str) -> Result<Option<String>, String> {
        let rows = self.native.store.list(cwd)?;
        Ok(rows
            .iter()
            .filter(|row| row["sessionId"].is_string())
            .max_by(|a, b| {
                a["lastTimestamp"]
                    .as_str()
                    .unwrap_or("")
                    .cmp(b["lastTimestamp"].as_str().unwrap_or(""))
            })
            .and_then(|row| row["sessionId"].as_str().map(str::to_owned)))
    }

    /// The profile id and model that `--profile` and `--model` ask for, read against the saved
    /// profiles before anything is written. `None` when neither was given.
    fn headless_model_choice(
        &self,
        cwd: &str,
        session: &str,
        profile: Option<&str>,
        model: Option<&str>,
    ) -> Result<Option<(String, String)>, String> {
        if profile.is_none() && model.is_none() {
            return Ok(None);
        }
        let config = self.native.config.get()?;
        let profiles = config["profiles"].as_array().cloned().unwrap_or_default();
        let named = |wanted: &str| {
            profiles
                .iter()
                .find(|profile| profile["id"] == json!(wanted))
                .or_else(|| {
                    profiles.iter().find(|profile| {
                        profile["name"]
                            .as_str()
                            .is_some_and(|name| name.eq_ignore_ascii_case(wanted))
                    })
                })
        };
        let chosen = match profile {
            Some(wanted) => named(wanted).ok_or_else(|| {
                let names = profiles
                    .iter()
                    .filter_map(|profile| profile["name"].as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("No provider profile is called {wanted}. The profiles are: {names}.")
            })?,
            None => {
                let current = self
                    .native
                    .store
                    .model_choice(cwd, session)?
                    .and_then(|choice| choice["profileId"].as_str().map(str::to_owned))
                    .or_else(|| config["activeProfileId"].as_str().map(str::to_owned))
                    .unwrap_or_default();
                named(&current).ok_or(
                    "This chat's provider profile no longer exists; name one with --profile.",
                )?
            }
        };
        let model = model
            .or_else(|| chosen["model"].as_str())
            .map(str::trim)
            .filter(|model| !model.is_empty())
            .ok_or_else(|| {
                format!(
                    "The profile {} has no default model; name one with --model.",
                    chosen["name"].as_str().unwrap_or("")
                )
            })?;
        Ok(Some((
            chosen["id"].as_str().unwrap_or("").to_owned(),
            model.to_owned(),
        )))
    }
}

/// How the last turn of `records` went, for `--output-format json` and the last line of
/// `stream-json`: its end, its answer (the text after its last tool call), its error, what was
/// declined with nobody there to approve, and the tokens its model requests reported. The journal is
/// the record; this only reads it.
pub fn turn_summary(records: &[Value]) -> Value {
    let Some(start) = records
        .iter()
        .rposition(|record| record["event"]["type"] == "turn_started")
    else {
        return json!({"status":"unknown","isError":true,"result":"","declined":[],"usage":{}});
    };
    let run = &records[start]["runId"];
    let mut answer = String::new();
    let mut status = "unknown";
    let mut error = Value::Null;
    let mut declined = Vec::new();
    let mut requests: BTreeMap<String, usage_report::Request> = BTreeMap::new();
    for record in records[start..]
        .iter()
        .filter(|record| record["runId"] == *run)
    {
        let event = &record["event"];
        match event["type"].as_str() {
            Some("assistant_message") => answer.push_str(event["text"].as_str().unwrap_or("")),
            Some("tool_call") => answer.clear(),
            Some("error") => error = event["message"].clone(),
            Some("unattended_decline") => {
                declined.push(json!({"name":event["name"],"target":event["target"]}));
            }
            Some("usage") => {
                let request = event["requestId"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("seq:{}", record["seq"]));
                requests
                    .entry(request)
                    .or_default()
                    .observe(&event["usage"], None);
            }
            Some("turn_ended") => status = event["status"].as_str().unwrap_or("unknown"),
            _ => {}
        }
    }
    let mut totals = usage_report::Totals::default();
    for request in requests.values() {
        totals.add(request);
    }
    let mut usage = json!({});
    totals.write(&mut usage);
    let mut summary = json!({"status":status,"isError":status != "completed","result":answer,"declined":declined,"usage":usage});
    if !error.is_null() {
        summary["error"] = error;
    }
    summary
}

/// A first turn refused before its first record (no provider, say) must not leave an empty chat.
fn remove_if_never_started(directory: Option<&Path>) {
    let Some(directory) = directory else {
        return;
    };
    let empty =
        std::fs::metadata(directory.join("journal.jsonl")).map_or(true, |file| file.len() == 0);
    if empty {
        let _ = std::fs::remove_dir_all(directory);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(patterns: &[ToolPattern]) -> Vec<Vec<String>> {
        patterns
            .iter()
            .map(|pattern| pattern.names.clone())
            .collect()
    }

    #[test]
    fn a_list_reads_as_claude_reads_one() {
        let patterns =
            parse_tool_list("read_file, run_command(git diff:*) Edit,mcp__docs", true).unwrap();
        assert_eq!(
            names(&patterns),
            vec![
                vec!["read_file".to_owned()],
                vec!["run_command".to_owned()],
                vec!["edit_file".to_owned(), "apply_patch".to_owned()],
                vec!["mcp__docs".to_owned()],
            ]
        );
        assert_eq!(patterns[1].text, "run_command(git diff:*)");
        assert_eq!(
            patterns[1].command,
            Some(CommandWords {
                words: "git diff".into(),
                exact: false
            })
        );
        let exact = parse_tool_list("Bash(npm test)", true).unwrap();
        assert_eq!(exact[0].names, vec!["run_command".to_owned()]);
        assert!(exact[0].command.as_ref().unwrap().exact);
        assert!(parse_tool_list("", true).unwrap().is_empty());
    }

    #[test]
    fn a_wrong_entry_is_refused_with_its_reason() {
        for (text, allow, said) in [
            ("read_file(x)", true, "only run_command"),
            ("run_command(git diff", true, "open"),
            ("run_command)", true, "did not open"),
            ("run_command(git)x", true, "closing parenthesis"),
            ("run_command(*)", true, "plain words"),
            ("run_command(rm $(x):*)", true, "plain words"),
            ("bad/name", true, "not a tool name"),
            (
                "run_command(bash:*)",
                true,
                "shell, interpreter or launcher",
            ),
        ] {
            let error = parse_tool_list(text, allow).unwrap_err();
            assert!(error.contains(said), "{text}: {error}");
        }
        // A shell may be refused outright: denial needs no script after it.
        assert!(parse_tool_list("run_command(bash:*)", false).is_ok());
    }

    fn policy(allowed: &str, disallowed: &str) -> HeadlessPolicy {
        HeadlessPolicy {
            allowed_tools: parse_tool_list(allowed, true).unwrap(),
            disallowed_tools: parse_tool_list(disallowed, false).unwrap(),
            ..HeadlessPolicy::default()
        }
    }

    #[test]
    fn an_allowed_command_is_one_simple_command_that_starts_with_its_words() {
        let policy = policy("run_command(git diff:*), Bash(npm test), write_file", "");
        let shell = "bash";
        let allows = |text: &str| {
            policy
                .allowing(&["run_command"], Some((text, shell)))
                .is_some()
        };
        assert!(allows("git diff --stat"));
        assert!(allows("git diff | head -20"));
        assert!(allows("npm test"));
        assert!(!allows("npm test --watch"), "exact words only");
        assert!(!allows("git diff; rm -rf /"));
        assert!(!allows("git diff && curl x"));
        assert!(!allows("git log"));
        assert!(policy
            .allowing(&["start_process"], Some(("git diff", shell)))
            .is_none());
        assert!(policy.allowing(&["write_file"], None).is_some());
        assert!(policy.allowing(&["edit_file"], None).is_none());
        // An MCP tool is allowed by any of its names.
        let mcp = self::policy("mcp__docs", "");
        assert!(mcp
            .allowing(&["mcp_ab12", "mcp__docs__search", "mcp__docs"], None)
            .is_some());
    }

    #[test]
    fn a_disallowed_command_is_refused_however_it_is_dressed() {
        let policy = policy("", "run_command(git push:*)");
        for text in [
            "git push",
            "git push --force origin main",
            "echo x && git push",
            "bash -c \"git push\"",
        ] {
            assert!(
                policy
                    .refusing_command("run_command", text, "bash")
                    .is_some(),
                "{text}"
            );
        }
        assert!(policy
            .refusing_command("run_command", "git pull", "bash")
            .is_none());
        assert!(policy
            .refusing_command("start_process", "git push", "bash")
            .is_none());
    }

    #[test]
    fn a_disallowed_tool_is_not_offered_and_an_unknown_name_is_found() {
        let mut snapshot = mcp::ToolsetSnapshot::builtins(mcp::ToolsetScope {
            plan: false,
            web_search: false,
            code_search: false,
            delegated: false,
            command_sandbox: true,
        });
        let offered = |snapshot: &mcp::ToolsetSnapshot, name: &str| {
            snapshot
                .definitions
                .iter()
                .any(|definition| definition["function"]["name"] == name)
        };
        assert!(offered(&snapshot, "run_command") && offered(&snapshot, "write_file"));
        let policy = policy("nothing_like_this", "Bash, write_file, run_command(rm:*)");
        assert_eq!(
            policy.unknown(&snapshot),
            vec!["nothing_like_this".to_owned()]
        );
        policy.narrow(&mut snapshot);
        assert!(!offered(&snapshot, "run_command"));
        assert!(!offered(&snapshot, "write_file"));
        assert!(offered(&snapshot, "read_file") && offered(&snapshot, "start_process"));

        // A Jira tool behind `atlassian_run` is taken out of its catalogue and its name index,
        // and is a name the command line may use.
        let catalogue = crate::atlassian::agent_tools::every_definition();
        snapshot
            .definitions
            .extend(crate::atlassian::agent_tools::surface(&catalogue));
        snapshot.hidden = catalogue;
        let jira = self::policy("", "jira_delete_issue");
        assert!(jira.unknown(&snapshot).is_empty());
        jira.narrow(&mut snapshot);
        let hidden = |name: &str| {
            snapshot
                .hidden
                .iter()
                .any(|definition| definition["function"]["name"] == name)
        };
        assert!(!hidden("jira_delete_issue") && hidden("jira_issue"));
        let index = snapshot
            .definitions
            .iter()
            .find(|definition| definition["function"]["name"] == "atlassian_tools")
            .unwrap()["function"]["description"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            !index.contains("jira_delete_issue,") && index.contains("jira_issue"),
            "{index}"
        );
    }

    #[test]
    fn the_journal_keeps_the_entries_as_typed() {
        let mut policy = policy("Bash(git:*)", "web_fetch");
        policy.max_turns = Some(3);
        policy.append_system_prompt = Some("Be brief.".into());
        assert_eq!(
            policy.journaled(),
            json!({"allowedTools":["Bash(git:*)"],"disallowedTools":["web_fetch"],"maxTurns":3,"appendSystemPrompt":"Be brief."})
        );
        let told = policy.system_messages();
        assert_eq!(told.len(), 2);
        assert!(told[0]["content"].as_str().unwrap().contains("Bash(git:*)"));
        assert_eq!(told[1]["content"], "Be brief.");
        assert!(HeadlessPolicy::default().system_messages().is_empty());
        assert!(HeadlessPolicy::default().is_empty());
    }

    #[test]
    fn a_summary_reads_the_last_turn_only() {
        let record =
            |run: &str, seq: u64, event: Value| json!({"runId":run,"seq":seq,"event":event});
        let records = vec![
            record("a", 1, json!({"type":"turn_started"})),
            record("a", 2, json!({"type":"assistant_message","text":"old"})),
            record("a", 3, json!({"type":"turn_ended","status":"completed"})),
            record("b", 4, json!({"type":"turn_started"})),
            record(
                "b",
                5,
                json!({"type":"assistant_message","text":"Looking."}),
            ),
            record("b", 6, json!({"type":"tool_call","toolCallId":"c"})),
            record(
                "b",
                7,
                json!({"type":"unattended_decline","name":"write_file","target":"x.txt"}),
            ),
            record(
                "b",
                8,
                json!({"type":"usage","requestId":"r1","usage":{"prompt_tokens":10,"completion_tokens":2}}),
            ),
            record(
                "b",
                9,
                json!({"type":"usage","requestId":"r1","usage":{"prompt_tokens":12,"completion_tokens":3}}),
            ),
            record(
                "b",
                10,
                json!({"type":"usage","requestId":"r2","usage":{"prompt_tokens":20,"completion_tokens":5,"prompt_tokens_details":{"cached_tokens":8}}}),
            ),
            record("b", 11, json!({"type":"assistant_message","text":"Done, "})),
            record(
                "b",
                12,
                json!({"type":"assistant_message","text":"mostly."}),
            ),
            record(
                "b",
                13,
                json!({"type":"turn_ended","status":"budget_exhausted"}),
            ),
        ];
        let summary = turn_summary(&records);
        assert_eq!(summary["status"], "budget_exhausted");
        assert_eq!(summary["isError"], true);
        assert_eq!(summary["result"], "Done, mostly.");
        assert_eq!(
            summary["declined"],
            json!([{"name":"write_file","target":"x.txt"}])
        );
        assert_eq!(summary["usage"]["requests"], 2);
        assert_eq!(summary["usage"]["promptTokens"], 32);
        assert_eq!(summary["usage"]["completionTokens"], 8);
        assert_eq!(summary["usage"]["cachedPromptTokens"], 8);
        assert!(summary.get("error").is_none());
        assert_eq!(turn_summary(&[])["status"], "unknown");
    }
}
