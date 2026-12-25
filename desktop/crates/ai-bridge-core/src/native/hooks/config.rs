//! The hook file: Claude Code's shape, parsed once into matcher groups.
use regex::Regex;

/// The events this runtime fires. Every other name in the file is skipped, not an error.
pub const EVENTS: [&str; 6] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "Stop",
    "SubagentStop",
];

/// One hook file may not be larger than this.
pub const MAX_FILE: usize = 1024 * 1024;
/// A hook that sets no timeout gets this many seconds. Claude Code's default is ten minutes; a
/// hung hook would hold a whole chat that long, so this runtime waits one minute unless told more.
pub const DEFAULT_TIMEOUT_SECS: u64 = 60;
/// The longest timeout a hook may ask for, in seconds.
pub const MAX_TIMEOUT_SECS: u64 = 600;

/// One command handler, as the file spells it.
#[derive(Clone, Default)]
pub struct CommandHook {
    pub command: String,
    pub timeout_secs: Option<u64>,
    pub shell: Option<String>,
    /// `args` in the file: `command` is then a program started with these arguments, with no
    /// shell in between (a hook that runs at every tool call should not start PowerShell first).
    pub args: Option<Vec<String>>,
    /// `async` in the file, as in Claude Code: the turn starts the hook and goes on. It can record
    /// what happened; it decides nothing, and nothing it prints is read.
    pub background: bool,
    /// Variables the app adds for its own plugins' hooks (their data folder, their root).
    pub env: Vec<(String, String)>,
    /// The hook was written for Claude Code: it sees Claude Code's tool names, inputs and results
    /// (`claude_shape`), and its `updatedToolOutput` replaces what the model reads of a result.
    pub claude_shape: bool,
}

impl CommandHook {
    /// The command as Settings and the journal show it: the program and its arguments, quoted
    /// where they hold a space.
    pub fn display(&self) -> String {
        let Some(args) = &self.args else {
            return self.command.clone();
        };
        std::iter::once(&self.command)
            .chain(args)
            .map(|part| {
                if part.contains(' ') {
                    format!("\"{part}\"")
                } else {
                    part.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// A matcher and the handlers under it. `entries` keeps each hook's position in the file so a
/// Delete in Settings removes exactly the one the user saw.
pub(crate) struct Group {
    matcher: Matcher,
    pub(crate) hooks: Vec<Entry>,
    /// Matched against Claude Code's tool names (`Bash`, `Read`, ...) instead of this app's.
    pub(crate) claude_shape: bool,
}

pub(crate) struct Entry {
    /// `<event>:<group index>:<hook index>` — addressable from Settings without guessing.
    pub id: String,
    pub matcher: Option<String>,
    pub hook: CommandHook,
}

/// Whether Settings may store this matcher: a word list or a regex that compiles.
pub(crate) fn valid_matcher(pattern: &str) -> Result<(), String> {
    Matcher::parse(Some(pattern)).map(|_| ())
}

/// `matcher.ts` in `claude` mode: absent, empty or `*` match everything; a pure word/pipe pattern
/// is an exact alternation; anything else is an unanchored regex.
enum Matcher {
    All,
    Literal(Vec<String>),
    Regex(Regex),
}

impl Matcher {
    fn parse(pattern: Option<&str>) -> Result<Self, String> {
        let Some(pattern) = pattern else {
            return Ok(Self::All);
        };
        if pattern.is_empty() || pattern == "*" {
            return Ok(Self::All);
        }
        if literal(pattern) {
            return Ok(Self::Literal(
                pattern.split('|').map(str::to_owned).collect(),
            ));
        }
        Regex::new(pattern)
            .map(Self::Regex)
            .map_err(|_| format!("Invalid matcher regular expression: {pattern}"))
    }

    fn matches(&self, query: &str) -> bool {
        match self {
            Self::All => true,
            Self::Literal(options) => options.iter().any(|option| option == query),
            Self::Regex(regex) => regex.is_match(query),
        }
    }
}

fn literal(pattern: &str) -> bool {
    !pattern.is_empty()
        && pattern
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'|')
}

/// One unsupported entry, listed in Settings instead of being an error.
pub(crate) struct Unsupported {
    pub event: String,
    pub kind: String,
}

/// The whole file, parsed. `hooks` keeps the events in the file's own order.
pub(crate) struct Parsed {
    pub groups: Vec<(&'static str, Group)>,
    pub unsupported: Vec<Unsupported>,
}

impl Parsed {
    /// The groups of one event, in file order.
    pub fn event(&self, event: &str) -> Vec<&Group> {
        self.groups
            .iter()
            .filter(|(name, _)| *name == event)
            .map(|(_, group)| group)
            .collect()
    }
}

fn known(event: &str) -> Option<&'static str> {
    EVENTS.iter().copied().find(|name| *name == event)
}

/// Parse the file's bytes. A structural problem fails the whole file: there is never a partial
/// set of hooks running. Unknown events and non-command handlers are skipped and reported.
pub fn parse(bytes: &[u8]) -> Result<Parsed, String> {
    if bytes.len() > MAX_FILE {
        return Err("The hooks file is larger than 1 MiB.".into());
    }
    let document: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|_| "The hooks file is not valid JSON.".to_owned())?;
    let object = document
        .as_object()
        .ok_or("The hooks file must hold a JSON object.")?;
    // A whole Claude Code settings file works too: its `hooks` key is the block. Otherwise the
    // document itself is the event map, so an inner block can be pasted as it is.
    let events = match object.get("hooks") {
        Some(value) => value
            .as_object()
            .ok_or("`hooks` must be an object of events.")?,
        None => object,
    };
    let mut parsed = Parsed {
        groups: Vec::new(),
        unsupported: Vec::new(),
    };
    for (event, value) in events {
        let Some(event) = known(event) else {
            parsed.unsupported.push(Unsupported {
                event: event.clone(),
                kind: "event".into(),
            });
            continue;
        };
        let groups = value
            .as_array()
            .ok_or_else(|| format!("{event} must be an array of matcher groups."))?;
        for (group_index, group) in groups.iter().enumerate() {
            let group = group
                .as_object()
                .ok_or_else(|| format!("{event} holds a matcher group that is not an object."))?;
            let pattern = match group.get("matcher") {
                None | Some(serde_json::Value::Null) => None,
                Some(serde_json::Value::String(text)) => Some(text.as_str()),
                Some(_) => return Err(format!("{event} has a matcher that is not text.")),
            };
            let handlers = group
                .get("hooks")
                .and_then(serde_json::Value::as_array)
                .ok_or_else(|| format!("{event} has a matcher group without a hooks array."))?;
            let matcher = Matcher::parse(pattern)?;
            let mut entries = Vec::new();
            for (hook_index, handler) in handlers.iter().enumerate() {
                let handler = handler
                    .as_object()
                    .ok_or_else(|| format!("{event} holds a handler that is not an object."))?;
                let kind = handler
                    .get("type")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("command");
                if kind != "command" {
                    parsed.unsupported.push(Unsupported {
                        event: event.into(),
                        kind: kind.into(),
                    });
                    continue;
                }
                let command = handler
                    .get("command")
                    .and_then(serde_json::Value::as_str)
                    .filter(|text| {
                        !text.trim().is_empty() && text.len() <= 64 * 1024 && !text.contains('\0')
                    })
                    .ok_or_else(|| {
                        format!("{event} has a command hook without a usable command.")
                    })?;
                let timeout_secs = match handler.get("timeout") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(value) => {
                        let seconds = value
                            .as_u64()
                            .filter(|s| (1..=MAX_TIMEOUT_SECS).contains(s));
                        Some(seconds.ok_or_else(|| {
                            format!("{event} has a timeout outside 1–{MAX_TIMEOUT_SECS} seconds.")
                        })?)
                    }
                };
                let shell = match handler.get("shell") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(value) => Some(
                        value
                            .as_str()
                            .filter(|text| {
                                !text.is_empty() && text.len() <= 32 && !text.contains('\0')
                            })
                            .ok_or_else(|| format!("{event} has a shell that is not a name."))?
                            .to_owned(),
                    ),
                };
                let args = match handler.get("args") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::Array(items)) if items.len() <= 64 => Some(
                        items
                            .iter()
                            .map(|item| {
                                item.as_str()
                                    .filter(|text| text.len() <= 16 * 1024 && !text.contains('\0'))
                                    .map(str::to_owned)
                            })
                            .collect::<Option<Vec<_>>>()
                            .ok_or_else(|| format!("{event} has args that are not text."))?,
                    ),
                    Some(_) => return Err(format!("{event} has args that are not a list.")),
                };
                let background = match handler.get("async") {
                    None | Some(serde_json::Value::Null) => false,
                    Some(value) => value.as_bool().ok_or_else(|| {
                        format!("{event} has an `async` that is not true or false.")
                    })?,
                };
                entries.push(Entry {
                    id: format!("{event}:{group_index}:{hook_index}"),
                    matcher: pattern.map(str::to_owned),
                    hook: CommandHook {
                        command: command.to_owned(),
                        timeout_secs,
                        shell,
                        args,
                        background,
                        ..CommandHook::default()
                    },
                });
            }
            if entries.is_empty() {
                continue;
            }
            parsed.groups.push((
                event,
                Group {
                    matcher,
                    hooks: entries,
                    claude_shape: false,
                },
            ));
        }
    }
    Ok(parsed)
}

impl Group {
    /// Whether this group applies. `None` means the event has no matcher subject, so the matcher
    /// is ignored and every group applies. A group of Claude Code's shape is matched by the name
    /// Claude Code gives the tool, `claude_query`.
    pub fn matches(&self, query: Option<&str>, claude_query: Option<&str>) -> bool {
        match (query, self.claude_shape) {
            (None, _) => true,
            (Some(query), false) => self.matcher.matches(query),
            (Some(query), true) => self.matcher.matches(claude_query.unwrap_or(query)),
        }
    }
}

/// The platform's default shell name, the same one `run_command` uses.
pub fn default_shell() -> &'static str {
    if cfg!(windows) {
        "powershell"
    } else {
        "sh"
    }
}
