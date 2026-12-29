//! A paired device that sees what happens and not what is in the files.
//!
//! The user pairs such a device when they want to steer the app from outside without what their files
//! hold leaving this computer. Every panel stays, with the names of files, chats, branches and issues,
//! the states and the counts. The text of files, diffs, command output, notes and descriptions is
//! replaced here, in the process that owns it, before a message is handed to the device's socket: a
//! page that hid it itself would have received it first.
//!
//! **Hidden unless allowed.** A string leaves as it is only under a key this file names, or when it is
//! one word of the app's own (`running`, `file_edit`). A message, a tool or a field added later is
//! hidden until somebody lists it here.
//!
//! What the user and the agent say to each other stays readable, without its code blocks, and so does
//! the command an approval is asked for, without the text it carries for a file: nobody can answer for
//! what they cannot see. Something the agent quotes in a sentence is therefore still a sentence.
//!
//! **A hidden line is a mark** of fixed length, made from the line with a key of this run of the app.
//! Equal lines get equal marks, so a page still counts the changed lines right, and the length says
//! nothing. The same mark is refused on the way back ([`ContentFilter::incoming`]): a page that saves
//! what it was shown must never write marks over the user's text.
//!
//! This withholds a range from one device the user chose it for. It does not change what a window, a
//! journal or a device with full access gets, so the rule that data keeps its original form holds.

use crate::protocol::{Envelope, MessageType};
use regex::Regex;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::sync::OnceLock;

/// The word the page translates when something is refused because it is about hidden contents.
pub const REFUSED_WORD: &str = "content";

const MARK_EDGE: &str = "\u{2592}\u{2592}";
const MARK_SYMBOLS: [char; 4] = ['\u{2591}', '\u{2592}', '\u{2593}', '\u{2588}'];
const MARK_LENGTH: usize = 12;

/// Requests of one page whose answers are still to come; the oldest go first.
const PENDING_LIMIT: usize = 1024;
/// Messages being streamed at once that are followed.
const STREAM_LIMIT: usize = 256;
/// A run without a space that is longer than this is no word.
const WORD_LIMIT: usize = 400;
const NAME_LIMIT: usize = 500;
const PATH_LIMIT: usize = 4096;

// ---------------------------------------------------------------------------------------------
// Marks

fn mark_key() -> &'static [u8; 32] {
    static KEY: OnceLock<[u8; 32]> = OnceLock::new();
    KEY.get_or_init(|| {
        let mut hasher = Sha256::new();
        for _ in 0..3 {
            hasher.update(uuid::Uuid::new_v4().as_bytes());
        }
        hasher.finalize().into()
    })
}

/// What stands in place of one line.
fn mark(line: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(mark_key());
    hasher.update(line.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::from(MARK_EDGE);
    for index in 0..MARK_LENGTH {
        let bits = digest[index / 4] >> ((index % 4) * 2) & 3;
        out.push(MARK_SYMBOLS[usize::from(bits)]);
    }
    out.push_str(MARK_EDGE);
    out
}

/// Whether `text` holds a mark, a shortened one included.
pub fn holds_mark(text: &str) -> bool {
    let mut run = 0;
    let mut edge = 0;
    for symbol in text.chars() {
        if MARK_SYMBOLS.contains(&symbol) {
            if run == edge && symbol == '\u{2592}' {
                edge += 1;
            }
            run += 1;
            if edge >= 2 && run >= 6 {
                return true;
            }
        } else {
            run = 0;
            edge = 0;
        }
    }
    false
}

fn value_holds_mark(value: &Value) -> bool {
    match value {
        Value::String(text) => holds_mark(text),
        Value::Array(items) => items.iter().any(value_holds_mark),
        Value::Object(object) => object
            .iter()
            .any(|(key, value)| holds_mark(key) || value_holds_mark(value)),
        _ => false,
    }
}

/// Every line hidden, blank ones left blank, the line ends kept.
fn hide(text: &str) -> String {
    let mut out = String::new();
    for piece in text.split_inclusive('\n') {
        let line = piece.trim_end_matches(['\n', '\r']);
        if !line.trim().is_empty() {
            out.push_str(&mark(line));
        }
        out.push_str(&piece[line.len()..]);
    }
    out
}

/// One line of a hunk: its sign stays, so the page can still count.
fn hide_hunk_line(line: &str) -> String {
    match line.chars().next() {
        Some(sign @ ('+' | '-' | ' ')) => format!("{sign}{}", hide(&line[1..])),
        _ => hide(line),
    }
}

/// A unified diff with its files, hunks and signs, and none of its text. Inside a hunk every line is
/// text whatever it looks like (a removed `-- x` reads `--- x`), so the hunk's own counts decide.
fn hide_diff(text: &str) -> String {
    static HUNK: OnceLock<Regex> = OnceLock::new();
    let hunk = HUNK.get_or_init(|| {
        Regex::new(r"^@@ -\d+(?:,(\d+))? \+\d+(?:,(\d+))? @@").expect("a fixed pattern")
    });
    const HEADERS: &[&str] = &[
        "diff --git ",
        "--- ",
        "+++ ",
        "index ",
        "new file mode ",
        "deleted file mode ",
        "old mode ",
        "new mode ",
        "similarity index ",
        "dissimilarity index ",
        "rename from ",
        "rename to ",
        "copy from ",
        "copy to ",
        "Binary files ",
    ];
    let (mut old, mut new) = (0u64, 0u64);
    let mut out = String::new();
    for piece in text.split_inclusive('\n') {
        let line = piece.trim_end_matches(['\n', '\r']);
        let ending = &piece[line.len()..];
        if old > 0 || new > 0 {
            match line.as_bytes().first() {
                Some(b'+') => new = new.saturating_sub(1),
                Some(b'-') => old = old.saturating_sub(1),
                Some(b'\\') => {}
                _ => {
                    old = old.saturating_sub(1);
                    new = new.saturating_sub(1);
                }
            }
            out.push_str(&hide_hunk_line(line));
        } else if let Some(found) = hunk.captures(line) {
            let count = |index: usize| {
                found
                    .get(index)
                    .map_or(1, |count| count.as_str().parse().unwrap_or(0))
            };
            (old, new) = (count(1), count(2));
            // What Git writes after the second `@@` is a line of the file.
            out.push_str(found.get(0).map_or("", |all| all.as_str()));
        } else if line == r"\ No newline at end of file"
            || HEADERS.iter().any(|header| line.starts_with(header))
        {
            out.push_str(line);
        } else {
            out.push_str(&hide(line));
        }
        out.push_str(ending);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Secrets inside text that stays readable

fn secret_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(concat!(
            r"(?s)-----BEGIN [A-Z ]{0,40}PRIVATE KEY-----.*?(?:-----END [A-Z ]{0,40}PRIVATE KEY-----|\z)",
            r"|\bAKIA[0-9A-Z]{16}\b",
            r"|\bgh[pousr]_[A-Za-z0-9]{20,}|\bgithub_pat_[A-Za-z0-9_]{20,}",
            r"|\bglpat-[A-Za-z0-9_-]{16,}",
            r"|\bxox[baprs]-[A-Za-z0-9-]{16,}",
            r"|\bsk[-_][A-Za-z0-9_-]{16,}",
            r"|\bAIza[0-9A-Za-z_-]{30,}",
            r"|\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}(?:\.[A-Za-z0-9_-]*)?",
            r"|(?i:\b(?:bearer|basic))\s+(?P<bearer>[A-Za-z0-9._~+/=-]{12,})",
            r"|://(?P<login>[^\s/@:]*:[^\s/@]+)@",
            r#"|(?i:(?:password|passwd|pwd|secret|token|api[_-]?key|access[_-]?key|parola|şifre|sifre)["']?\s*[:=]\s*["']?)(?P<value>[^\s"',;]{4,})"#,
        ))
        .expect("a fixed pattern")
    })
}

/// Where the secrets of `text` are.
fn secrets_in(text: &str) -> Vec<(usize, usize)> {
    secret_pattern()
        .captures_iter(text)
        .filter_map(|found| {
            ["bearer", "login", "value"]
                .into_iter()
                .find_map(|name| found.name(name))
                .or_else(|| found.get(0))
                .map(|part| (part.start(), part.end()))
        })
        .collect()
}

/// `text[from..to]` with the secrets that `text` holds there hidden.
fn scrub_part(text: &str, from: usize, to: usize) -> String {
    let mut out = String::new();
    let mut at = from;
    for (start, end) in secrets_in(text) {
        if end <= at || start >= to {
            continue;
        }
        if start > at {
            out.push_str(&text[at..start]);
        }
        out.push_str(&mark(&text[start..end]));
        at = end.min(to);
    }
    out.push_str(&text[at..to]);
    out
}

fn scrub(text: &str) -> String {
    scrub_part(text, 0, text.len())
}

/// A command as it will run, without its secrets and without the text it carries for a file: the
/// body of a here-document or of a PowerShell here-string.
fn show_command(text: &str) -> String {
    static HEREDOC: OnceLock<Regex> = OnceLock::new();
    let heredoc = HEREDOC.get_or_init(|| {
        Regex::new(r#"<<[-~]?\s*(?:'([^'\n]+)'|"([^"\n]+)"|\\?([A-Za-z_][A-Za-z0-9_]*))"#)
            .expect("a fixed pattern")
    });
    let mut until: VecDeque<String> = VecDeque::new();
    let mut out = String::new();
    for piece in text.split_inclusive('\n') {
        let line = piece.trim_end_matches(['\n', '\r']);
        if let Some(end) = until.front() {
            let closes = if end == "'@" || end == "\"@" {
                line.trim_start().starts_with(end.as_str())
            } else {
                line.trim() == end
            };
            if closes {
                until.pop_front();
                out.push_str(piece);
            } else {
                out.push_str(&hide(piece));
            }
            continue;
        }
        match line.trim_end() {
            opened if opened.ends_with("@'") => until.push_back("'@".into()),
            opened if opened.ends_with("@\"") => until.push_back("\"@".into()),
            _ => until.extend(heredoc.captures_iter(line).filter_map(|found| {
                (1..=3)
                    .find_map(|index| found.get(index))
                    .map(|word| word.as_str().to_owned())
            })),
        }
        out.push_str(piece);
    }
    scrub(&out)
}

// ---------------------------------------------------------------------------------------------
// Conversation text

/// What closes the block the text is in.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Block {
    Fence(char, usize),
    PrivateKey,
    /// The page joined in the middle of a message: whether this is code cannot be known.
    Unknown,
}

/// Follows a message as it comes, in pieces of any size, and passes on what is not code.
#[derive(Clone, Debug, Default)]
struct Prose {
    block: Option<Block>,
    /// The current line so far, and how much of it was passed on.
    line: String,
    sent: usize,
}

/// A line without what may stand before a fence: spaces, quote marks, a list's bullet or number.
fn after_markers(line: &str) -> &str {
    let mut rest = line.trim_start();
    loop {
        let next = rest
            .strip_prefix('>')
            .or_else(|| rest.strip_prefix("- "))
            .or_else(|| rest.strip_prefix("* "))
            .or_else(|| rest.strip_prefix("+ "))
            .or_else(|| {
                let digits = rest.trim_start_matches(|c: char| c.is_ascii_digit());
                (digits.len() < rest.len())
                    .then(|| {
                        digits
                            .strip_prefix(". ")
                            .or_else(|| digits.strip_prefix(") "))
                    })
                    .flatten()
            });
        match next {
            Some(next) => rest = next.trim_start(),
            None => return rest,
        }
    }
}

fn fence_run(text: &str) -> Option<(char, usize)> {
    let sign = text.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let run = text.chars().take_while(|c| *c == sign).count();
    (run >= 3).then_some((sign, run))
}

fn opens(line: &str) -> Option<Block> {
    if line.contains("-----BEGIN ") && line.contains("PRIVATE KEY") {
        return Some(Block::PrivateKey);
    }
    let rest = after_markers(line);
    let (sign, run) = fence_run(rest)?;
    // Three backticks and what they quote on one line are a piece of a sentence, not a block.
    (sign == '~' || !rest[run..].contains('`')).then_some(Block::Fence(sign, run))
}

fn closes(block: &Block, line: &str) -> bool {
    match block {
        Block::Fence(sign, run) => {
            let rest = after_markers(line);
            fence_run(rest).is_some_and(|(found, length)| {
                found == *sign && length >= *run && rest[length..].trim().is_empty()
            })
        }
        Block::PrivateKey => line.contains("-----END "),
        Block::Unknown => false,
    }
}

impl Prose {
    fn unknown() -> Self {
        Self {
            block: Some(Block::Unknown),
            ..Self::default()
        }
    }

    fn end_line(&mut self, ending: &str, out: &mut String) {
        let line = std::mem::take(&mut self.line);
        let sent = std::mem::take(&mut self.sent);
        match &self.block {
            Some(block) => {
                if closes(block, &line) {
                    out.push_str(&line);
                    self.block = None;
                } else {
                    out.push_str(&hide(&line));
                }
            }
            None => {
                out.push_str(&scrub_part(&line, sent, line.len()));
                self.block = opens(&line);
            }
        }
        out.push_str(ending);
    }

    fn push(&mut self, text: &str) -> String {
        let mut out = String::new();
        for piece in text.split_inclusive('\n') {
            match piece.strip_suffix('\n') {
                Some(rest) => {
                    self.line.push_str(rest);
                    self.end_line("\n", &mut out);
                }
                None => self.line.push_str(piece),
            }
        }
        if self.block.is_none() && self.line.len() > self.sent {
            // The last word waits until it is whole: half a key looks like nothing.
            let whole = self
                .line
                .rfind(char::is_whitespace)
                .map_or(0, |at| {
                    at + self.line[at..].chars().next().map_or(1, char::len_utf8)
                })
                .max(self.sent);
            if self.line.len() - whole <= WORD_LIMIT {
                out.push_str(&scrub_part(&self.line, self.sent, whole));
                self.sent = whole;
            }
        }
        out
    }

    fn finish(&mut self) -> String {
        let mut out = String::new();
        if !self.line.is_empty() {
            self.end_line("", &mut out);
        }
        out
    }
}

/// A whole message: its sentences, with code blocks and secrets hidden.
fn prose(text: &str) -> String {
    let mut follow = Prose::default();
    let mut out = follow.push(text);
    out.push_str(&follow.finish());
    out
}

// ---------------------------------------------------------------------------------------------
// What a message is

/// How the strings of a message are looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Policy {
    /// Holds nothing of the user's files, accounts or work.
    Open,
    /// The app's own settings: shown, without what holds a key, a command or a text.
    Settings,
    /// What the user and the agent say, and the chats it is said in.
    Conversation,
    /// The default: only the keys this file names.
    Named,
    /// As `Named`, where `summary` is the title of an issue.
    Issues,
    /// Other people's words: not even the titles.
    Private,
    /// Not sent at all.
    Withheld,
}

fn policy(kind: MessageType) -> Policy {
    use MessageType as M;
    match kind {
        M::GET_VERSION
        | M::CHECK_FOR_UPDATE
        | M::UPDATE_AVAILABLE
        | M::UPDATE_CHECKED
        | M::UPDATE_WITHDRAWN
        | M::UPDATE_PROGRESS
        | M::GET_ENGINE_CAPABILITIES
        | M::GET_NATIVE_MODELS
        | M::GET_NATIVE_TOOLS
        | M::GET_HARNESS_STATUS
        | M::HARNESS_INSTALL_STATUS
        | M::LIST_SYSTEM_SOUNDS
        | M::TRANSCRIBE_AUDIO
        | M::REMOTE_CONTENT_HIDDEN
        | M::GET_OFFICE
        | M::UPDATE_OFFICE
        | M::OFFICE_CHANGED
        | M::BUY_OFFICE_ITEM
        | M::EQUIP_OFFICE_ITEM
        | M::UPDATE_OFFICE_LOOK
        | M::ARRANGE_OFFICE_DESK
        | M::BUY_OFFICE_ROOM_ITEM
        | M::PLACE_OFFICE_ROOM_ITEM
        | M::INTERACT_IN_OFFICE
        | M::SEND_OFFICE_GIFT
        | M::BUY_OFFICE_COIN
        | M::PLAY_OFFICE_SONG
        | M::START_OFFICE_FOOSBALL
        | M::ACCEPT_OFFICE_FOOSBALL
        | M::LEAVE_OFFICE_FOOSBALL
        | M::EXCHANGE_OFFICE_FOOSBALL_FRAME
        | M::BUILD_OFFICE_SNOWMAN
        | M::USE_OFFICE_BOARD
        | M::ROAM_IN_OFFICE
        | M::SWITCH_OFFICE_ROOM_ITEM
        | M::SEND_OFFICE_CHAT
        | M::WATCH_OFFICE_CHAT
        | M::GET_OFFICE_CHAT
        | M::OFFICE_CHAT => Policy::Open,

        M::GET_SETTINGS
        | M::SAVE_SETTINGS
        | M::SETTINGS_CHANGED
        | M::SETTINGS_FILE_STATUS
        | M::GET_CLAUDE_SETTINGS
        | M::SAVE_CLAUDE_SETTINGS
        | M::CLAUDE_SETTINGS_CHANGED
        | M::GET_CLAUDE_CONFIG_DIR
        | M::SAVE_CLAUDE_CONFIG_DIR
        | M::GET_CLI_CONFIG
        | M::GET_CLI_UPDATE_INFO
        | M::GET_NATIVE_PROVIDER
        | M::UPDATE_NATIVE_PROVIDER
        | M::CREATE_NATIVE_PROFILE
        | M::DELETE_NATIVE_PROFILE
        | M::SET_NATIVE_MODEL
        | M::GET_MCP_SERVERS
        | M::GET_NATIVE_MCP_SERVERS
        | M::NATIVE_MCP_SERVERS_UPDATED
        | M::GET_NATIVE_TOOL_APPROVALS
        | M::GET_NATIVE_PLUGINS
        | M::GET_NATIVE_SKILLS
        | M::SET_NATIVE_SKILL_ENABLED
        | M::NATIVE_SKILLS_UPDATED
        | M::GET_NATIVE_AGENTS
        | M::SET_NATIVE_AGENT_ENABLED
        | M::NATIVE_AGENTS_UPDATED
        | M::GET_NATIVE_WEB_SEARCH
        | M::UPDATE_NATIVE_WEB_SEARCH
        | M::GET_AVAILABLE_TERMINALS
        | M::GET_AVAILABLE_EDITORS
        | M::GET_VOICE_CONTROL
        | M::SPEECH_ENGINE_STATUS => Policy::Settings,

        M::SEND_MESSAGE
        // The text of a `/command` is what the user says with it.
        | M::GET_NATIVE_COMMANDS
        | M::USER_MESSAGE_BROADCAST
        | M::TASK_QUEUE_CHANGED
        | M::GET_RUNTIME_TASKS
        | M::STEER_QUEUED_TASK
        | M::REORDER_QUEUED_TASKS
        | M::MERGE_QUEUED_TASKS
        | M::CANCEL_QUEUED_TASK
        | M::UPDATE_QUEUED_TASK
        | M::INTERRUPT_WITH_QUEUED_TASK
        | M::NATIVE_HELD_MESSAGES
        | M::DELETE_NATIVE_HELD_MESSAGE
        | M::WITHDRAW_STOPPED_MESSAGE
        | M::TOOL_RESPONSE
        | M::SCHEDULE_MESSAGE
        | M::UPDATE_SCHEDULED_MESSAGE
        | M::GET_SCHEDULED_MESSAGES
        | M::GET_ALL_SCHEDULED_MESSAGES
        | M::SCHEDULED_MESSAGE_UPDATED
        | M::UPDATE_NATIVE_GOAL
        | M::STEER_NATIVE_TASK
        | M::NATIVE_TASK_STEERS
        | M::LOAD_PROMPT_HISTORY
        | M::PROMPT_SUGGESTION
        | M::IMPROVE_MESSAGE
        | M::SUMMARIZE_CHAT
        | M::WRITE_GIT_COMMIT_MESSAGE
        | M::GET_SESSIONS
        | M::SESSIONS_UPDATED
        | M::GET_CHILD_SESSIONS
        | M::GET_SESSION_PARENT => Policy::Conversation,

        M::GET_JIRA_ISSUES
        | M::GET_JIRA_ISSUE
        | M::GET_JIRA_WORKLOG_DRAFTS
        | M::GET_BITBUCKET_PULL_REQUEST_DRAFT => Policy::Issues,

        M::GET_MAIL
        | M::UPDATE_MAIL
        | M::CHECK_MAIL
        | M::SET_MAIL_DONE
        | M::MAIL_CHANGED
        | M::VOICE_CONTROL_EVENT => Policy::Private,

        M::TERMINAL_OUTPUT | M::PLAY_VOICE_AUDIO => Policy::Withheld,

        _ => Policy::Named,
    }
}

/// Why a device that does not see contents may not send this, and whether its page says so. What is
/// quiet is asked for by the page itself while it draws, and nobody clicked anything.
pub fn refusal(kind: &str) -> Option<(&'static str, bool)> {
    use MessageType as M;
    let kind = kind.parse::<MessageType>().ok()?;
    match kind {
        M::TERMINAL_OPEN => Some((
            "A terminal shows what is in the files, and this device does not see their contents.",
            true,
        )),
        M::TERMINAL_WRITE | M::TERMINAL_RESIZE | M::TERMINAL_CLOSE => Some((
            "This device does not see the contents of files, so it has no terminal.",
            false,
        )),
        // Which files hold a word says what is in them, one guess at a time.
        M::SEARCH_PROJECT_CONTENT => Some((
            "Searching inside files is off on this device, because it does not see their contents.",
            true,
        )),
        M::GET_WINDOWS_USER_ENV | M::SAVE_WINDOWS_USER_ENV => Some((
            "Environment variables can hold keys, so they are not shown on this device.",
            false,
        )),
        M::GET_NATIVE_IMAGE => Some((
            "This device does not see the contents of files, pictures included.",
            false,
        )),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// Keys

/// Always the text itself, whatever it looks like and whoever sends it.
const CONTENT_KEYS: &[&str] = &[
    "after",
    "afterLines",
    "afterText",
    "after_text",
    "base64",
    "before",
    "beforeLines",
    "beforeText",
    "body",
    "content",
    "data",
    "dataUrl",
    "description",
    "excerpt",
    "input",
    "newContent",
    "new_source",
    "new_string",
    "newString",
    "newText",
    "oldContent",
    "old_string",
    "oldString",
    "oldText",
    "originalFile",
    "output",
    "preview",
    "raw",
    "result",
    "snippet",
    "source_text",
    "stderr",
    "stderrSummary",
    "stdout",
    "stdoutSummary",
    "summary",
    "text",
    "value",
];

const DIFF_KEYS: &[&str] = &["diff", "diffText", "patch"];

const PATH_KEYS: &[&str] = &[
    "path",
    "paths",
    "file",
    "file_path",
    "files",
    "notebook_path",
    "cwd",
    "dir",
    "directory",
    "folder",
    "folders",
    "root",
    "roots",
    "repository",
    "repositoryRoot",
    "scope",
    "worktree",
    "written",
    "conflicts",
    "staged",
    "unstaged",
    "untracked",
    "transcript_path",
];

const PATH_ENDS: &[&str] = &[
    "Path",
    "Paths",
    "Dir",
    "Directory",
    "Folder",
    "Cwd",
    "Roots",
];

/// Names, titles and other single lines a panel is made of.
const NAME_KEYS: &[&str] = &[
    "agent",
    "agents",
    "alias",
    "assignee",
    "author",
    "base",
    "branch",
    "branches",
    "color",
    "displayId",
    "emoji",
    "event",
    "from",
    "head",
    "headline",
    "harness",
    "icon",
    "issue",
    "issues",
    "jql",
    "key",
    "keys",
    "label",
    "labels",
    "language",
    "languages",
    "mcp_servers",
    "model",
    "models",
    "name",
    "names",
    "owner",
    "parents",
    "plugins",
    "priority",
    "project",
    "refs",
    "remote",
    "reviewer",
    "shortcut",
    "skills",
    "slash_commands",
    "slug",
    "sprint",
    "subject",
    "timeSpent",
    "timezone",
    "title",
    "to",
    "tools",
    "upstream",
    "url",
    "user",
    "version",
    "webUrl",
];

const NAME_ENDS: &[&str] = &[
    "Name", "Title", "Branch", "Url", "Version", "Model", "Label", "Key", "Slug",
];

const ID_KEYS: &[&str] = &[
    "id",
    "ids",
    "uuid",
    "uuids",
    "sha",
    "hash",
    "commit",
    "head",
    "tree",
    "parent_tool_use_id",
    "leafUuid",
];

const ID_ENDS: &[&str] = &[
    "Id", "Ids", "_id", "Uuid", "Uuids", "Sha", "Commit", "Revision",
];

/// Sentences of the app's own, or of the agent about its work.
const SENTENCE_KEYS: &[&str] = &[
    "error",
    "errors",
    "notice",
    "notices",
    "reason",
    "why",
    "warning",
    "warnings",
    "message",
    "objective",
    "prompt",
    "goal",
    "doing",
    "step",
    "systemMessage",
];

fn is_named(key: &str, exact: &[&str], ends: &[&str]) -> bool {
    exact.contains(&key) || ends.iter().any(|end| key.ends_with(end))
}

/// What a setting must not show, by what its key says it is.
fn is_sensitive_setting(key: &str) -> bool {
    if matches!(
        key,
        "credentialLocation" | "credentialSource" | "keyLocation"
    ) {
        return false;
    }
    let lower = key.to_ascii_lowercase();
    [
        "token",
        "secret",
        "password",
        "credential",
        "apikey",
        "api_key",
    ]
    .iter()
    .any(|word| lower.contains(word))
        || matches!(
            key,
            "env"
                | "headers"
                | "extraBody"
                | "args"
                | "command"
                | "text"
                | "content"
                | "body"
                | "prompt"
                | "instructions"
                | "hooks"
                | "raw"
                | "commands_history"
                | "memories"
                | "routines"
                | "taskTemplates"
        )
}

fn matches_shape(pattern: &'static OnceLock<Regex>, source: &str, text: &str) -> bool {
    pattern
        .get_or_init(|| Regex::new(source).expect("a fixed pattern"))
        .is_match(text)
}

/// One word of the app's own vocabulary, or a time.
fn is_plain_word(text: &str) -> bool {
    static WORD: OnceLock<Regex> = OnceLock::new();
    text.is_empty()
        || matches_shape(
            &WORD,
            r"^(?:[a-z][a-z]{0,24}(?:[_-][a-z]{1,24}){0,5}|[a-z]{1,20}(?:[A-Z][a-z]{1,20}){1,4}|[A-Z][A-Z_]{1,40}|[A-Z][a-z]{1,20}|\d{4}-\d{2}-\d{2}(?:T[\d:.]{5,15}(?:Z|[+-]\d{2}:?\d{2})?)?)$",
            text,
        )
}

fn is_identifier(text: &str) -> bool {
    static IDENTIFIER: OnceLock<Regex> = OnceLock::new();
    matches_shape(&IDENTIFIER, r"^[A-Za-z0-9_.:#@~/+-]{0,200}$", text)
}

fn one_line(text: &str, limit: usize) -> bool {
    text.len() <= limit && !text.contains(['\n', '\r'])
}

fn show_line(text: &str, limit: usize) -> String {
    if one_line(text, limit) {
        scrub(text)
    } else {
        hide(text)
    }
}

/// A picture or another file sent as text.
fn is_encoded(text: &str) -> bool {
    text.starts_with("data:")
        || (text.len() > 512
            && text.bytes().all(|b| {
                b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_')
            }))
}

/// Tools whose arguments and answers are the conversation: a question, a plan.
fn is_talking_tool(name: &str) -> bool {
    matches!(
        name,
        "ask_user"
            | "AskUserQuestion"
            | "ExitPlanMode"
            | "EnterPlanMode"
            | "TodoWrite"
            | "update_plan"
            | "write_plan"
            | "propose_task_plan"
            | "offer_new_chat"
            | "request_secret"
    )
}

// ---------------------------------------------------------------------------------------------
// The filter of one connection

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct StreamKey {
    session: String,
    message: String,
    thinking: bool,
}

#[derive(Clone, Debug)]
struct Followed {
    seq: u64,
    prose: Prose,
}

/// What a request may do on its way in.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    /// `(why, whether the page tells the user)`.
    Refuse(&'static str, bool),
}

/// Hides contents from one connection. Messages must pass in the order they are sent: a code block
/// that is still being written is known only from what came before it.
#[derive(Debug, Default)]
pub struct ContentFilter {
    pending: HashMap<String, MessageType>,
    order: VecDeque<String>,
    streams: HashMap<StreamKey, Followed>,
    /// Sessions something of was already seen, so that a message not seen yet is a new one.
    known: std::collections::HashSet<String>,
    /// The block of a Claude Code message being streamed, by session.
    blocks: HashMap<String, Prose>,
    /// What stands behind the hidden lines of the `/commands` this page was given: it sends their text
    /// back as the user's message, and the agent has to get the text itself.
    commands: HashMap<String, String>,
}

impl ContentFilter {
    /// Look at what the device sends, before the router does. Remembers what was asked, so that the
    /// answer is judged by its question.
    pub fn incoming(&mut self, envelope: &mut Envelope) -> Verdict {
        if let Some((reason, told)) = refusal(&envelope.kind) {
            return Verdict::Refuse(reason, told);
        }
        let kind = envelope.kind.parse::<MessageType>().ok();
        if let Some(payload) = envelope.payload.as_mut() {
            if matches!(
                kind,
                Some(MessageType::SEND_MESSAGE | MessageType::SCHEDULE_MESSAGE)
            ) {
                self.restore_commands(payload);
            }
            // Nothing else hidden may come back as if the user had written it. An approval sends back
            // what the card was given. Left out, the core uses the original, which is what the user
            // means by Allow.
            if kind == Some(MessageType::TOOL_RESPONSE)
                && payload.get("updatedInput").is_some_and(value_holds_mark)
            {
                if let Some(payload) = payload.as_object_mut() {
                    payload.remove("updatedInput");
                }
            }
            if value_holds_mark(payload) {
                return Verdict::Refuse(
                    "This holds text that is hidden on this device. Change it on the computer, so that the hidden text is not lost.",
                    true,
                );
            }
        }
        if let (Some(id), Some(kind)) = (&envelope.request_id, kind) {
            if self.pending.insert(id.clone(), kind).is_none() {
                self.order.push_back(id.clone());
            }
            while self.order.len() > PENDING_LIMIT {
                if let Some(oldest) = self.order.pop_front() {
                    self.pending.remove(&oldest);
                }
            }
        }
        Verdict::Pass
    }

    /// The envelope as the device may have it; `None` when it is not sent at all.
    pub fn outgoing(&mut self, envelope: &Envelope) -> Option<Envelope> {
        let sent = envelope.kind.parse::<MessageType>().ok();
        let answers = matches!(sent, Some(MessageType::ACK | MessageType::ERROR));
        let kind = if answers {
            let id = envelope
                .payload
                .as_ref()
                .and_then(|payload| payload.get("requestId"))
                .and_then(Value::as_str);
            id.and_then(|id| {
                self.order.retain(|waiting| waiting != id);
                self.pending.remove(id)
            })
        } else {
            sent
        };
        // An answer to nothing that is known here, or a kind that is not known, is the default.
        let policy = kind.map_or(Policy::Named, policy);
        if policy == Policy::Withheld {
            return None;
        }
        if kind == Some(MessageType::GET_NATIVE_COMMANDS) {
            if let Some(payload) = &envelope.payload {
                self.remember_commands(payload);
            }
        }
        let mut out = envelope.clone();
        if policy == Policy::Open {
            return Some(out);
        }
        if let Some(payload) = out.payload.take() {
            let live = kind == Some(MessageType::ENGINE_EVENT);
            let session = envelope.session_id.clone().unwrap_or_default();
            let mut walk = Walk {
                filter: self,
                policy,
                live,
                replayed: HashMap::new(),
                session,
            };
            let hidden = walk.value("", payload);
            let replayed = std::mem::take(&mut walk.replayed);
            self.take_replay(replayed);
            out.payload = Some(hidden);
        }
        Some(out)
    }

    fn remember_commands(&mut self, payload: &Value) {
        self.commands.clear();
        let bodies = payload
            .as_object()
            .into_iter()
            .flat_map(Map::values)
            .filter_map(Value::as_array)
            .flatten()
            .filter_map(|command| command.get("body").and_then(Value::as_str));
        for body in bodies {
            let shown = prose(body);
            if shown.split('\n').count() != body.split('\n').count() {
                continue;
            }
            for (shown, line) in shown.split('\n').zip(body.split('\n')) {
                if holds_mark(shown) {
                    self.commands
                        .insert(shown.trim().to_owned(), line.to_owned());
                }
            }
        }
    }

    fn restore_commands(&self, value: &mut Value) {
        match value {
            Value::String(text) if holds_mark(text) => {
                let lines: Vec<String> = text
                    .split('\n')
                    .map(|line| match self.commands.get(line.trim()) {
                        Some(original) => original.clone(),
                        None => line.to_owned(),
                    })
                    .collect();
                *text = lines.join("\n");
            }
            Value::Array(items) => items
                .iter_mut()
                .for_each(|item| self.restore_commands(item)),
            Value::Object(object) => object
                .values_mut()
                .for_each(|item| self.restore_commands(item)),
            _ => {}
        }
    }

    /// A page that loads a chat gets the message being written up to now, and the rest live.
    fn take_replay(&mut self, replayed: HashMap<StreamKey, Followed>) {
        for (key, replay) in replayed {
            let newer = self.streams.get(&key).is_none_or(|live| {
                replay.seq >= live.seq || live.prose.block == Some(Block::Unknown)
            });
            if newer {
                self.follow(key, replay);
            }
        }
    }

    fn follow(&mut self, key: StreamKey, followed: Followed) {
        if self.streams.len() >= STREAM_LIMIT && !self.streams.contains_key(&key) {
            // Never with a live reply lost silently: one that is dropped is hidden from there on.
            self.streams.clear();
            self.known.clear();
        }
        self.streams.insert(key, followed);
    }
}

struct Walk<'a> {
    filter: &'a mut ContentFilter,
    policy: Policy,
    /// One live event, and not a history being read again.
    live: bool,
    replayed: HashMap<StreamKey, Followed>,
    session: String,
}

fn text_of<'v>(object: &'v Map<String, Value>, key: &str) -> &'v str {
    object.get(key).and_then(Value::as_str).unwrap_or("")
}

impl Walk<'_> {
    fn value(&mut self, key: &str, value: Value) -> Value {
        match value {
            Value::String(text) => Value::String(self.string(key, text)),
            Value::Array(items) => Value::Array(
                items
                    .into_iter()
                    .map(|item| match item {
                        // A hunk is an array of signed lines.
                        Value::String(line) if key == "lines" => {
                            Value::String(hide_hunk_line(&line))
                        }
                        item => self.value(key, item),
                    })
                    .collect(),
            ),
            Value::Object(object) => self.object(key, object),
            other => other,
        }
    }

    fn string(&self, key: &str, text: String) -> String {
        if is_encoded(&text) {
            return mark(&text);
        }
        if DIFF_KEYS.contains(&key) {
            return hide_diff(&text);
        }
        match self.policy {
            Policy::Settings => {
                if is_sensitive_setting(key) {
                    hide(&text)
                } else {
                    scrub(&text)
                }
            }
            Policy::Conversation => match key {
                "stdout" | "stderr" | "output" | "data" | "base64" | "raw" => hide(&text),
                _ => prose(&text),
            },
            Policy::Private => {
                if (is_named(key, ID_KEYS, ID_ENDS) && is_identifier(&text))
                    || matches!(key, "error" | "notice")
                    || (matches!(
                        key,
                        "state"
                            | "status"
                            | "kind"
                            | "mode"
                            | "phase"
                            | "type"
                            | "received"
                            | "due"
                    ) && is_plain_word(&text))
                {
                    text
                } else {
                    hide(&text)
                }
            }
            Policy::Issues if key == "summary" => show_line(&text, NAME_LIMIT),
            _ => named(key, text),
        }
    }

    fn fields(&mut self, object: Map<String, Value>) -> Map<String, Value> {
        object
            .into_iter()
            .map(|(key, value)| {
                let value = self.value(&key, value);
                (key, value)
            })
            .collect()
    }

    fn object(&mut self, key: &str, object: Map<String, Value>) -> Value {
        if self.policy == Policy::Settings && is_sensitive_setting(key) {
            return hidden_tree(Value::Object(object), false);
        }
        if object.get("runtimeId").and_then(Value::as_str) == Some("native")
            && object.get("event").is_some_and(Value::is_object)
        {
            return Value::Object(self.engine_record(object));
        }
        if is_cli_entry(&object) {
            return Value::Object(self.cli_entry(object));
        }
        if is_tool_call(&object) {
            return Value::Object(self.tool_call(object));
        }
        Value::Object(self.fields(object))
    }

    // --- the built-in agent -------------------------------------------------------------------

    fn engine_record(&mut self, mut record: Map<String, Value>) -> Map<String, Value> {
        // The provider's own frames hold the whole request and answer. Nothing on a page reads them.
        record.remove("provider");
        let session = text_of(&record, "sessionId").to_owned();
        let seq = record.get("seq").and_then(Value::as_u64).unwrap_or(0);
        if let Some(Value::Object(event)) = record.remove("event") {
            let event = self.engine_event(&session, seq, event);
            record.insert("event".into(), Value::Object(event));
        }
        self.filter.known.insert(session);
        record
            .into_iter()
            .map(|(key, value)| match value {
                Value::String(text) => {
                    let text = named(&key, text);
                    (key, Value::String(text))
                }
                value => (key, value),
            })
            .collect()
    }

    fn engine_event(
        &mut self,
        session: &str,
        seq: u64,
        mut event: Map<String, Value>,
    ) -> Map<String, Value> {
        let kind = text_of(&event, "type").to_owned();
        match kind.as_str() {
            "text_delta" | "reasoning_delta" => {
                let key = StreamKey {
                    session: session.to_owned(),
                    message: text_of(&event, "messageId").to_owned(),
                    thinking: kind == "reasoning_delta",
                };
                let text = text_of(&event, "text").to_owned();
                let shown = self.stream(key, seq, &text);
                event.insert("text".into(), shown.into());
                event
            }
            "assistant_message" => {
                let message = text_of(&event, "messageId").to_owned();
                for thinking in [false, true] {
                    let key = StreamKey {
                        session: session.to_owned(),
                        message: message.clone(),
                        thinking,
                    };
                    self.replayed.remove(&key);
                    self.filter.streams.remove(&key);
                }
                self.talk(event, &["text", "reasoning"])
            }
            "turn_started" | "steer_message" | "auto_continue" => self.talk(event, &["content"]),
            "plan_updated" | "goal_set" | "goal_updated" => {
                let before = std::mem::replace(&mut self.policy, Policy::Conversation);
                let event = self.fields(event);
                self.policy = before;
                event
            }
            "tool_call"
            | "tool_intent"
            | "tool_result"
            | "permission_requested"
            | "permission_granted"
            | "mcp_script_call" => self.tool_call(event),
            "mcp_response" | "provider_message" | "prompt_prefix" | "toolset_snapshot"
            | "early_step" => event
                .into_iter()
                .map(|(key, value)| {
                    let value = match key.as_str() {
                        "raw" | "message" | "messages" | "definitions" | "step" | "text" => {
                            hidden_tree(value, true)
                        }
                        _ => self.value(&key, value),
                    };
                    (key, value)
                })
                .collect(),
            _ => self.fields(event),
        }
    }

    /// `event` with what is said under `spoken`, and the rest by name.
    fn talk(&mut self, event: Map<String, Value>, spoken: &[&str]) -> Map<String, Value> {
        event
            .into_iter()
            .map(|(key, value)| {
                let value = match value {
                    Value::String(text) if spoken.contains(&key.as_str()) => {
                        Value::String(prose(&text))
                    }
                    value => self.value(&key, value),
                };
                (key, value)
            })
            .collect()
    }

    fn stream(&mut self, key: StreamKey, seq: u64, text: &str) -> String {
        // A history starts at the beginning of the message it holds: the page of a chat is cut
        // between turns.
        let start = |known: bool| Followed {
            seq,
            prose: if known {
                Prose::default()
            } else {
                Prose::unknown()
            },
        };
        if !self.live {
            let followed = self.replayed.entry(key).or_insert_with(|| start(true));
            followed.seq = seq;
            return followed.prose.push(text);
        }
        if !self.filter.streams.contains_key(&key) {
            let followed = start(self.filter.known.contains(&key.session));
            self.filter.follow(key.clone(), followed);
        }
        let Some(followed) = self.filter.streams.get_mut(&key) else {
            return hide(text);
        };
        followed.seq = seq;
        followed.prose.push(text)
    }

    // --- tools --------------------------------------------------------------------------------

    /// A call, its card or its answer, of any agent.
    fn tool_call(&mut self, call: Map<String, Value>) -> Map<String, Value> {
        let name = ["name", "tool_name", "toolName", "tool"]
            .into_iter()
            .map(|key| text_of(&call, key))
            .find(|name| !name.is_empty())
            .unwrap_or("")
            .to_owned();
        let talking = is_talking_tool(&name);
        call.into_iter()
            .map(|(key, value)| {
                let value = match key.as_str() {
                    "arguments" | "input" | "preview" | "content" | "tool_input" | "result"
                    | "tool_result" | "toolUseResult" | "tool_use_result" => {
                        if talking {
                            talking_tree(&key, value)
                        } else {
                            tool_tree(&key, value)
                        }
                    }
                    "name" | "tool_name" | "toolName" | "tool" => match value {
                        Value::String(text) if is_identifier(&text) => Value::String(text),
                        value => hidden_tree(value, true),
                    },
                    "rule" | "command" => tool_tree(&key, value),
                    "description" | "title" => match value {
                        Value::String(text) => Value::String(show_line(&text, NAME_LIMIT)),
                        value => tool_tree(&key, value),
                    },
                    "permission_suggestions" | "permissionSuggestions" | "suggestions" => {
                        tool_tree(&key, value)
                    }
                    _ => match value {
                        Value::String(text) => Value::String(named(&key, text)),
                        value => tool_tree(&key, value),
                    },
                };
                (key, value)
            })
            .collect()
    }

    // --- Claude Code and the agents that speak like it ------------------------------------------

    fn cli_entry(&mut self, entry: Map<String, Value>) -> Map<String, Value> {
        let kind = text_of(&entry, "type").to_owned();
        let session = [
            text_of(&entry, "session_id"),
            text_of(&entry, "sessionId"),
            &self.session,
        ]
        .into_iter()
        .find(|id| !id.is_empty())
        .unwrap_or("")
        .to_owned();
        let flag = |key: &str| entry.get(key).and_then(Value::as_bool) == Some(true);
        // Written for the model: a summary of the chat, a file it was reminded of.
        let internal = flag("isMeta") || flag("isCompactSummary");
        entry
            .into_iter()
            .map(|(key, value)| {
                let value = match (key.as_str(), value) {
                    ("event", Value::Object(event)) if kind == "stream_event" => {
                        Value::Object(self.cli_stream(&session, event))
                    }
                    ("message", Value::Object(message)) => {
                        Value::Object(self.cli_message(message, internal))
                    }
                    ("request", Value::Object(request)) => {
                        if is_tool_call(&request) {
                            Value::Object(self.tool_call(request))
                        } else {
                            tool_tree("request", Value::Object(request))
                        }
                    }
                    ("toolUseResult" | "tool_use_result", value) => tool_tree(&key, value),
                    ("result", Value::String(text)) if kind == "result" => {
                        Value::String(prose(&text))
                    }
                    ("summary", Value::String(text)) if kind == "summary" => {
                        Value::String(show_line(&text, NAME_LIMIT))
                    }
                    ("attachment", value) => tool_tree("attachment", value),
                    (_, Value::String(text)) => Value::String(named(&key, text)),
                    (_, value) => self.value(&key, value),
                };
                (key, value)
            })
            .collect()
    }

    fn cli_message(&mut self, message: Map<String, Value>, internal: bool) -> Map<String, Value> {
        message
            .into_iter()
            .map(|(key, value)| {
                let value = match (key.as_str(), value) {
                    ("content", Value::String(text)) => {
                        Value::String(if internal { hide(&text) } else { prose(&text) })
                    }
                    ("content", Value::Array(blocks)) => Value::Array(
                        blocks
                            .into_iter()
                            .map(|block| self.cli_block(block, internal))
                            .collect(),
                    ),
                    (_, value) => self.value(&key, value),
                };
                (key, value)
            })
            .collect()
    }

    fn cli_block(&mut self, block: Value, internal: bool) -> Value {
        let Value::Object(block) = block else {
            return hidden_tree(block, true);
        };
        match text_of(&block, "type") {
            "text" | "thinking" if !internal => {
                Value::Object(self.talk(block, &["text", "thinking"]))
            }
            "tool_use" | "server_tool_use" | "tool_result" => Value::Object(self.tool_call(block)),
            _ => tool_tree("block", Value::Object(block)),
        }
    }

    fn cli_stream(&mut self, session: &str, event: Map<String, Value>) -> Map<String, Value> {
        let kind = text_of(&event, "type").to_owned();
        if matches!(
            kind.as_str(),
            "message_start" | "content_block_start" | "content_block_stop"
        ) {
            self.filter
                .blocks
                .insert(session.to_owned(), Prose::default());
        }
        event
            .into_iter()
            .map(|(key, value)| {
                let value = match (key.as_str(), value) {
                    ("content_block", block) => self.cli_block(block, false),
                    ("message", Value::Object(message)) => {
                        Value::Object(self.cli_message(message, false))
                    }
                    ("delta", Value::Object(delta)) => {
                        let follow = self
                            .filter
                            .blocks
                            .entry(session.to_owned())
                            .or_insert_with(Prose::unknown);
                        Value::Object(
                            delta
                                .into_iter()
                                .map(|(key, value)| {
                                    let value = match (key.as_str(), value) {
                                        ("text" | "thinking", Value::String(text)) => {
                                            Value::String(follow.push(&text))
                                        }
                                        // Half of a call says nothing on its own; the whole one
                                        // follows in the message.
                                        ("partial_json", Value::String(_)) => {
                                            Value::String(String::new())
                                        }
                                        (_, Value::String(text)) => {
                                            Value::String(named(&key, text))
                                        }
                                        (_, value) => tool_tree(&key, value),
                                    };
                                    (key, value)
                                })
                                .collect(),
                        )
                    }
                    (_, value) => self.value(&key, value),
                };
                (key, value)
            })
            .collect()
    }
}

/// A string under a key this file names, or hidden.
fn named(key: &str, text: String) -> String {
    if is_encoded(&text) {
        return mark(&text);
    }
    if CONTENT_KEYS.contains(&key) {
        return hide(&text);
    }
    let shown = if SENTENCE_KEYS.contains(&key) {
        return prose(&text);
    } else if is_named(key, PATH_KEYS, PATH_ENDS) {
        one_line(&text, PATH_LIMIT)
    } else if is_named(key, ID_KEYS, ID_ENDS) && is_identifier(&text) {
        // Not looked at for secrets: an id that is changed finds nothing.
        return text;
    } else if is_named(key, NAME_KEYS, NAME_ENDS) {
        one_line(&text, NAME_LIMIT)
    } else {
        // Git's one-letter state of a file is a full stop when there is none.
        is_plain_word(&text) || (matches!(key, "index" | "worktree") && text.len() == 1)
    };
    if shown {
        scrub(&text)
    } else {
        hide(&text)
    }
}

fn is_cli_entry(object: &Map<String, Value>) -> bool {
    let has = |key: &str| object.contains_key(key);
    match text_of(object, "type") {
        "user" | "assistant" => object.get("message").is_some_and(Value::is_object),
        "stream_event" => object.get("event").is_some_and(Value::is_object),
        "control_request" | "control_response" | "control_cancel_request" => true,
        "system" | "result" | "summary" | "attachment" | "progress" | "rate_limit_event" => {
            has("uuid") || has("session_id") || has("sessionId") || has("leafUuid")
        }
        _ => false,
    }
}

fn is_tool_call(object: &Map<String, Value>) -> bool {
    let named = ["name", "tool_name", "toolName", "tool"]
        .iter()
        .any(|key| object.get(*key).is_some_and(Value::is_string));
    let carries = ["arguments", "input", "preview", "tool_input"]
        .iter()
        .any(|key| object.contains_key(*key));
    named && carries
}

/// What a question or a plan holds. The words of a question are left as they are but for secrets: the
/// answer names the question by its words.
fn talking_tree(key: &str, value: Value) -> Value {
    match value {
        Value::String(text) if is_encoded(&text) => Value::String(mark(&text)),
        Value::String(text) => Value::String(match key {
            "question" | "header" | "label" => scrub(&text),
            _ => prose(&text),
        }),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| talking_tree(key, item))
                .collect(),
        ),
        Value::Object(object) => Value::Object(
            object
                .into_iter()
                .map(|(key, value)| {
                    let value = talking_tree(&key, value);
                    (key, value)
                })
                .collect(),
        ),
        other => other,
    }
}

/// The arguments, the card or the answer of a tool: any shape, from any server. Where it works and what
/// it runs stay; what it reads or writes does not.
fn tool_tree(key: &str, value: Value) -> Value {
    const COMMANDS: &[&str] = &[
        "command",
        "rule",
        "ruleContent",
        "rulePrefix",
        "shell",
        "prefix",
        "rules",
    ];
    const LINES: &[&str] = &[
        "branch",
        "endpointOrCommand",
        "glob",
        "originalToolName",
        "pattern",
        "previousBranch",
        "query",
        "resourceName",
        "server",
        "serverName",
        "sharedWith",
        "tool",
        "toolName",
        "uri",
        "url",
        "environment",
        "agent",
        "subagent_type",
        "title",
        "language",
        "warning",
    ];
    /// One word of the tool's own.
    const WORDS: &[&str] = &[
        "behavior",
        "change",
        "destination",
        "kind",
        "mode",
        "outcome",
        "product",
        "protocol",
        "scope",
        "side",
        "state",
        "status",
        "subtype",
        "termination",
        "transport",
        "type",
    ];
    match value {
        Value::String(text) => Value::String(if is_encoded(&text) {
            mark(&text)
        } else if DIFF_KEYS.contains(&key) {
            hide_diff(&text)
        } else if COMMANDS.contains(&key) {
            show_command(&text)
        } else if key == "message" || key == "notice" {
            prose(&text)
        } else if LINES.contains(&key) {
            show_line(&text, NAME_LIMIT)
        } else if is_named(key, PATH_KEYS, PATH_ENDS) && key != "scope" {
            show_line(&text, PATH_LIMIT)
        } else if (WORDS.contains(&key) && is_plain_word(&text))
            || (is_named(key, &["id"], &["Id", "_id"]) && is_identifier(&text))
        {
            text
        } else {
            hide_answer(&text)
        }),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| match item {
                    Value::String(line) if key == "lines" => Value::String(hide_hunk_line(&line)),
                    item => tool_tree(key, item),
                })
                .collect(),
        ),
        Value::Object(object) => {
            // Data of a server's own making: even its numbers and names say something.
            if matches!(
                key,
                "structuredContent" | "_meta" | "raw" | "structured_content"
            ) {
                return hidden_tree(Value::Object(object), true);
            }
            // What a command may reach is why the card is there.
            if key == "sandbox" {
                return scrubbed_tree(Value::Object(object));
            }
            Value::Object(
                object
                    .into_iter()
                    .map(|(key, value)| {
                        let value = tool_tree(&key, value);
                        (key, value)
                    })
                    .collect(),
            )
        }
        other => other,
    }
}

/// The answer of a tool. That the user declined it is the app's own mark, which the page looks for.
fn hide_answer(text: &str) -> String {
    let declined = crate::chat::tool_decision::USER_DECLINED_PREFIX;
    match text.strip_prefix(declined) {
        Some(rest) => format!("{declined}{}", hide(rest)),
        None => hide(text),
    }
}

fn scrubbed_tree(value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(scrub(&text)),
        Value::Array(items) => Value::Array(items.into_iter().map(scrubbed_tree).collect()),
        Value::Object(object) => Value::Object(
            object
                .into_iter()
                .map(|(key, value)| (key, scrubbed_tree(value)))
                .collect(),
        ),
        other => other,
    }
}

/// Nothing but the shape; with `numbers`, not even those.
fn hidden_tree(value: Value, numbers: bool) -> Value {
    match value {
        Value::String(text) => Value::String(hide(&text)),
        Value::Number(_) if numbers => Value::from(0),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| hidden_tree(item, numbers))
                .collect(),
        ),
        Value::Object(object) => Value::Object(
            object
                .into_iter()
                .map(|(key, value)| {
                    let key = if is_plain_word(&key) || (!numbers && is_identifier(&key)) {
                        key
                    } else {
                        mark(&key)
                    };
                    (key, hidden_tree(value, numbers))
                })
                .collect(),
        ),
        other => other,
    }
}

#[cfg(test)]
mod tests;
