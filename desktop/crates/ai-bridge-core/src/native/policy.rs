//! Authorization policy. It decides only whether the user's earlier exact grant or a user-created
//! command prefix rule covers this action; it never decides how far the executed process can
//! reach. Reach is enforced by the platform sandbox ([`super::sandbox`]) or stated as unavailable;
//! a missing sandbox never widens authority.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The exact command identity remembered by a session grant. A changed shell, cwd, command,
/// timeout, effective environment, secret variable or enforced sandbox scope is a new approval;
/// there is no prefix or wildcard form.
pub(crate) fn command_grant_key(preview: &Value) -> String {
    json!([
        preview["shell"],
        preview["cwd"],
        preview["command"],
        preview["timeoutMs"],
        preview["environmentSha256"],
        preview["secretVariables"],
        super::sandbox::scope(&preview["sandbox"])
    ])
    .to_string()
}

/// The only automatic path for an exact grant. Git metadata and hardlinked files always ask even
/// with a grant.
pub(crate) fn may_skip_approval(granted: bool, git_metadata: bool, hardlinked: bool) -> bool {
    granted && !git_metadata && !hardlinked
}

/// One user-created command prefix rule.
///
/// The shell, the workspace roots and the command environment digest captured at creation are part
/// of the rule: a rule never travels to another shell, project or environment. The prefix is plain
/// words; it never contains a wildcard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CommandRule {
    pub id: String,
    pub shell: String,
    pub prefix: String,
    pub roots: Vec<String>,
    pub environment_sha256: String,
}

/// Every character that can chain, redirect, substitute or group a command in cmd, PowerShell or
/// a POSIX shell. A command that contains one of them is never matched by a prefix rule. `$(` is
/// covered by `(`; `{}` and `()` are included because both shells group with them. Erring towards
/// asking is deliberate: an unmatched rule only shows the ordinary permission card.
const CHAINING: &[char] = &[
    ';', '&', '|', '>', '<', '`', '%', '^', '{', '}', '(', ')', '\n', '\r', '\0',
];

/// The two characters a shell splits words on here. Newlines and carriage returns are refused
/// above; no other whitespace is a separator, so a no-break or vertical space stays part of a word.
fn is_separator(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// The words of a command, or `None` when it is not one fully resolvable simple command.
///
/// Quotes are accepted only as a whole word (`"two words"`); any other use is refused rather than
/// guessed at. An empty word and a leading `NAME=value` assignment are refused too.
pub(crate) fn command_words(command: &str) -> Option<Vec<String>> {
    if command.chars().any(|c| CHAINING.contains(&c)) {
        return None;
    }
    let mut words = Vec::new();
    let mut chars = command.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| is_separator(*c)) {
            chars.next();
        }
        let Some(&first) = chars.peek() else { break };
        let word = if first == '"' || first == '\'' {
            chars.next();
            let mut word = String::new();
            loop {
                let next = chars.next()?;
                if next == first {
                    break;
                }
                if next == '"' || next == '\'' {
                    return None;
                }
                word.push(next);
            }
            if chars.peek().is_some_and(|c| !is_separator(*c)) {
                return None;
            }
            word
        } else {
            let mut word = String::new();
            while let Some(&next) = chars.peek() {
                if is_separator(next) {
                    break;
                }
                if next == '"' || next == '\'' {
                    return None;
                }
                chars.next();
                word.push(next);
            }
            word
        };
        if word.is_empty() || (words.is_empty() && word.contains('=')) {
            return None;
        }
        words.push(word);
    }
    (!words.is_empty()).then_some(words)
}

/// How the shell a command runs in treats the few trailing forms a rule looks through. An unknown
/// shell has no such forms: its command must be one simple command, as for every shell before them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ShellFamily {
    Posix,
    PowerShell,
    Cmd,
}

fn shell_family(shell: &str) -> Option<ShellFamily> {
    match launcher_name(shell).as_str() {
        "sh" | "bash" | "dash" | "zsh" => Some(ShellFamily::Posix),
        "powershell" | "pwsh" => Some(ShellFamily::PowerShell),
        "cmd" => Some(ShellFamily::Cmd),
        _ => None,
    }
}

/// The redirections that only move or drop output. The null device is spelled the way this shell
/// reads it: `> /dev/null` in PowerShell or cmd is a write to a file of that name, so it asks.
fn harmless_redirection(text: &str, family: ShellFamily) -> Option<&str> {
    let devices: &[&str] = match family {
        ShellFamily::Posix => &["/dev/null"],
        ShellFamily::PowerShell => &["$null"],
        ShellFamily::Cmd => &["NUL", "nul"],
    };
    let tail = |form: &str| {
        text.strip_suffix(form)
            .filter(|rest| rest.ends_with(is_separator))
    };
    if let Some(rest) = tail("2>&1") {
        return Some(rest);
    }
    for device in devices {
        for operator in [">", "1>", "2>"] {
            let rest = tail(&format!("{operator}{device}"))
                .or_else(|| tail(&format!("{operator} {device}")));
            if rest.is_some() {
                return rest;
            }
        }
    }
    None
}

/// A whole number, as the filters below take one.
fn is_count(word: &str) -> bool {
    !word.is_empty() && word.len() <= 12 && word.bytes().all(|byte| byte.is_ascii_digit())
}

/// A pattern a filter may read literally. The characters refused here are the ones a shell can
/// still expand after the quotes are gone (`$`, globs, history) and the ones that make it an option.
fn is_plain_pattern(word: &str) -> bool {
    !word.is_empty()
        && !word.starts_with('-')
        && !word.contains(['$', '@', '*', '?', '[', ']', '~', '!', '#', '\\', '"', '\''])
}

/// One bundle of these single-letter flags, such as `-il`.
fn is_flag_bundle(word: &str, allowed: &str) -> bool {
    word.strip_prefix('-')
        .is_some_and(|flags| !flags.is_empty() && flags.chars().all(|c| allowed.contains(c)))
}

/// Only flag bundles, so `sort -o file` or `uniq a b` never passes.
fn only_flags(args: &[String], allowed: &str) -> bool {
    args.iter().all(|arg| is_flag_bundle(arg, allowed))
}

/// `head`/`tail`: at most one count, from standard input only (`-5`, `-n 5`, `-n5`, `-c 5`,
/// `--lines=5`). `tail -f` and a file name ask.
fn is_count_filter(args: &[String]) -> bool {
    let is_value = |word: &str| is_count(word.strip_prefix('+').unwrap_or(word));
    match args {
        [] => true,
        [flag] => {
            flag.strip_prefix('-').is_some_and(|rest| {
                is_count(rest) || rest.strip_prefix(['n', 'c']).is_some_and(is_value)
            }) || flag
                .strip_prefix("--lines=")
                .or_else(|| flag.strip_prefix("--bytes="))
                .is_some_and(is_value)
        }
        [flag, value] => matches!(flag.as_str(), "-n" | "-c") && is_value(value),
        _ => false,
    }
}

/// `cut`: fields or characters of standard input, nothing else.
fn is_cut_filter(args: &[String]) -> bool {
    let is_list = |word: &str| {
        !word.is_empty()
            && word
                .chars()
                .all(|c| c.is_ascii_digit() || c == ',' || c == '-')
    };
    let is_delimiter = |word: &str| word.chars().count() == 1 && is_plain_pattern(word);
    let mut words = args.iter().map(String::as_str);
    while let Some(word) = words.next() {
        let good = match word {
            "-f" | "-c" => words.next().is_some_and(is_list),
            "-d" => words.next().is_some_and(is_delimiter),
            _ => {
                let (Some(flag), Some(value)) = (word.get(..2), word.get(2..)) else {
                    return false;
                };
                match flag {
                    "-f" | "-c" => is_list(value),
                    "-d" => is_delimiter(value),
                    _ => false,
                }
            }
        };
        if !good {
            return false;
        }
    }
    true
}

/// `grep`/`rg` over standard input: one plain pattern and flags that only change what is matched
/// or how it prints. A file name, `rg --pre` (which runs a program) and every other option ask.
fn is_pattern_filter(args: &[String]) -> bool {
    let mut pattern = false;
    let mut words = args.iter().map(String::as_str);
    while let Some(word) = words.next() {
        let good = match word {
            "-A" | "-B" | "-C" | "-m" => words.next().is_some_and(is_count),
            "-e" if !pattern => {
                pattern = true;
                words.next().is_some_and(is_plain_pattern)
            }
            _ if word.starts_with('-') => {
                word.strip_prefix('-')
                    .and_then(|rest| rest.strip_prefix(['A', 'B', 'C', 'm']))
                    .is_some_and(is_count)
                    || is_flag_bundle(word, "ivncEFwxqoHhs")
            }
            _ if !pattern => {
                pattern = true;
                is_plain_pattern(word)
            }
            _ => false,
        };
        if !good {
            return false;
        }
    }
    pattern
}

/// PowerShell's own forms: `Select-Object -First N`, `-Last N` and `Select-String pattern`.
fn is_powershell_filter(name: &str, args: &[String]) -> bool {
    let name = name.to_ascii_lowercase();
    match (name.as_str(), args) {
        ("select-object" | "select", [flag, count]) => {
            (flag.eq_ignore_ascii_case("-First") || flag.eq_ignore_ascii_case("-Last"))
                && is_count(count)
        }
        ("select-string" | "sls", [pattern]) => is_plain_pattern(pattern),
        ("select-string" | "sls", [flag, pattern]) => {
            flag.eq_ignore_ascii_case("-Pattern") && is_plain_pattern(pattern)
        }
        _ => false,
    }
}

/// Whether the text after a pipe is one read-only filter of what the command wrote. A fixed list
/// with an allowed form for each program: the names alone would let `sort -o`, `uniq a b` or
/// `rg --pre` write a file or run a program.
fn is_read_only_filter(text: &str, family: ShellFamily) -> bool {
    let Some(words) = command_words(text) else {
        return false;
    };
    let (name, args) = (words[0].as_str(), &words[1..]);
    match name {
        "head" | "tail" => is_count_filter(args),
        "wc" => only_flags(args, "lcwmL"),
        "sort" => only_flags(args, "rnufhVb"),
        "uniq" => only_flags(args, "cdui"),
        "cut" => is_cut_filter(args),
        "grep" | "rg" => is_pattern_filter(args),
        _ => family == ShellFamily::PowerShell && is_powershell_filter(name, args),
    }
}

/// The words a rule judges this command by: the one simple command, with a narrow set of trailing
/// forms looked through because they add no reach: harmless redirections and one last pipe to a
/// read-only filter. This is not a shell parser. Anything else, on either side of the pipe, still
/// reaches [`command_words`] whole, whose refusal of every metacharacter (even quoted, because a
/// double quote does not stop `$(` and a single quote means nothing to cmd) sends it to the card.
///
/// Splitting at the last `|` cannot mistake a quoted one: quotes that span the split leave one
/// side unbalanced, which [`command_words`] refuses, and a `|` left inside the head refuses too.
pub(crate) fn rule_command_words(command: &str, shell: &str) -> Option<Vec<String>> {
    let Some(family) = shell_family(shell) else {
        return command_words(command);
    };
    let mut head = command;
    if let Some(pipe) = command.rfind('|') {
        if !is_read_only_filter(&command[pipe + 1..], family) {
            return None;
        }
        head = &command[..pipe];
    }
    let mut looked_through = head.len() != command.len();
    loop {
        head = head.trim_end_matches(is_separator);
        let Some(rest) = harmless_redirection(head, family) else {
            break;
        };
        head = rest;
        looked_through = true;
    }
    // A POSIX backslash here would turn the form it stands before into a literal argument.
    if looked_through && head.ends_with('\\') {
        return None;
    }
    command_words(head)
}

/// How many leading words name the operation of a well-known CLI with subcommands. The longest key
/// that matches wins, so `gh pr view 1` becomes `gh pr view` and `npm run build` keeps `build`. A
/// program not listed here keeps the narrow program-and-first-argument proposal.
const SUBCOMMAND_ARITY: &[(&str, usize)] = &[
    ("gh", 3),
    ("gh browse", 2),
    ("gh status", 2),
    ("git", 2),
    ("git lfs", 3),
    ("git remote", 3),
    ("git stash", 3),
    ("git submodule", 3),
    ("git worktree", 3),
    ("npm", 2),
    ("npm exec", 3),
    ("npm run", 3),
    ("npm run-script", 3),
    ("pnpm", 2),
    ("pnpm dlx", 3),
    ("pnpm exec", 3),
    ("pnpm run", 3),
    ("yarn", 2),
    ("yarn dlx", 3),
    ("yarn run", 3),
    ("cargo", 2),
    ("docker", 2),
    ("docker compose", 3),
    ("docker container", 3),
    ("docker exec", 3),
    ("docker image", 3),
    ("docker network", 3),
    ("docker run", 3),
    ("docker system", 3),
    ("docker volume", 3),
    ("kubectl", 2),
    ("kubectl auth", 3),
    ("kubectl config", 3),
    ("kubectl exec", 3),
    ("kubectl rollout", 3),
    ("go", 2),
    ("go mod", 3),
    ("go run", 3),
    ("go tool", 3),
    ("dotnet", 2),
    ("dotnet ef", 3),
    ("dotnet nuget", 3),
    ("dotnet tool", 3),
    ("pip", 2),
    ("pip3", 2),
    ("uv", 2),
    ("uv pip", 3),
    ("uv python", 3),
    ("uv run", 3),
    ("uv tool", 3),
    ("bun", 2),
    ("bun run", 3),
    ("bun x", 3),
];

/// The table entry for these words, or `None` for a program the table does not know.
fn subcommand_arity(words: &[String]) -> Option<usize> {
    let lookup = |key: &str| {
        SUBCOMMAND_ARITY
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, arity)| *arity)
    };
    let program = launcher_name(&words[0]);
    let mut arity = lookup(&program)?;
    if let Some(argument) = words.get(1) {
        if let Some(longer) = lookup(&format!("{program} {argument}")) {
            arity = longer;
        }
    }
    Some(arity)
}

/// The prefix the approval card proposes. For a CLI in [`SUBCOMMAND_ARITY`] that is its whole
/// operation (`gh pr view`), and nothing when a flag sits among those words or the command stops
/// short of them: `gh pr` as a rule would also allow `gh pr merge`.
///
/// For any other program it is the program plus its first argument, when that argument is not a
/// flag. A command whose first argument is a flag proposes nothing: the next word is that flag's
/// value, and a rule for the program alone would trust whatever the flag is told to run. `None`
/// also covers a command that is not one simple command and a launcher that would be an open rule
/// (see [`rule_prefix_refusal`]).
pub(crate) fn proposed_prefix(command: &str, shell: &str) -> Option<String> {
    let words = rule_command_words(command, shell)?;
    let prefix = if let Some(arity) = subcommand_arity(&words) {
        // `+` is cargo's toolchain selector, which is an option in everything but its spelling.
        if words.len() < arity
            || words[1..arity]
                .iter()
                .any(|word| is_flag(word) || word.starts_with('+'))
        {
            return None;
        }
        words[..arity].to_vec()
    } else {
        match words.get(1) {
            None => vec![words[0].clone()],
            Some(argument) if is_flag(argument) => return None,
            Some(argument) => vec![words[0].clone(), argument.clone()],
        }
    };
    let prefix = prefix.join(" ");
    rule_prefix_refusal(&prefix).is_none().then_some(prefix)
}

/// The words of a user-typed prefix, or `None` when it is not plain words.
pub(crate) fn prefix_words(prefix: &str) -> Option<Vec<String>> {
    if prefix.len() > 512 {
        return None;
    }
    command_words(prefix)
}

/// What a shell, interpreter or launcher reads as an option. `/` is included because `cmd /c` runs
/// whatever follows it, which is exactly the open rule this guard exists to refuse.
fn is_flag(word: &str) -> bool {
    word.starts_with('-') || word.starts_with('/')
}

/// Words whose second non-flag argument is a script or command in its own right. A one-word rule
/// for any of them, or one followed by a flag, would allow whatever that program is told to run.
const OPEN_LAUNCHERS: &[&str] = &[
    "bash",
    "sh",
    "zsh",
    "fish",
    "dash",
    "cmd",
    "powershell",
    "pwsh",
    "wsl",
    "env",
    "sudo",
    "su",
    "runas",
    "start",
    "xargs",
    "nohup",
    "python",
    "python3",
    "py",
    "node",
    "deno",
    "bun",
    "ruby",
    "perl",
    "php",
    "lua",
    "npx",
    "pnpx",
    "bunx",
    "uvx",
    "iex",
    "invoke-expression",
    // Run the command after them as it is: `timeout 600 git push` is `git push`.
    "timeout",
    "time",
    "nice",
    "command",
    "exec",
    "call",
    "start-process",
    ".",
    "source",
    "&",
];

/// The program name a launcher comparison uses: the last path segment, lowercased, with one
/// Windows script suffix removed. `C:\Windows\System32\CMD.EXE` is `cmd`.
fn launcher_name(word: &str) -> String {
    let name = word
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(word)
        .to_ascii_lowercase();
    for suffix in [".exe", ".cmd", ".bat", ".ps1"] {
        if let Some(stripped) = name.strip_suffix(suffix) {
            return stripped.to_owned();
        }
    }
    name
}

/// `python`, `bash -c`, `cmd /c`, `C:\Windows\System32\cmd.exe /c …`: a rule that starts with one
/// of these and does not name a non-flag script or command would allow anything after it.
fn is_open_launcher(words: &[String]) -> bool {
    let Some(first) = words.first() else {
        return false;
    };
    let name = launcher_name(first);
    OPEN_LAUNCHERS.contains(&name.as_str()) && (words.len() < 2 || is_flag(&words[1]))
}

/// Why a prefix cannot be a rule, in the words the editor shows. `None` means it may be stored.
pub(crate) fn rule_prefix_refusal(prefix: &str) -> Option<String> {
    let words = prefix_words(prefix)?;
    if !is_open_launcher(&words) {
        return None;
    }
    Some(format!(
        "`{}` is a shell, interpreter or launcher. A rule for it needs a non-flag script or command, so it cannot allow whatever it is told to run.",
        launcher_name(&words[0])
    ))
}

/// Whole-word prefix: every rule word equals the command word at its position. Case-sensitive, so
/// `cargo test` never matches `cargo TEST`, `cargo testx` or `./cargo test`.
fn has_word_prefix(prefix: &[String], command: &[String]) -> bool {
    prefix.len() <= command.len() && prefix.iter().zip(command).all(|(a, b)| a == b)
}

/// The command-side facts a prefix rule is matched against.
#[derive(Clone, Copy)]
pub(crate) struct RuleContext<'a> {
    pub shell: &'a str,
    pub roots: &'a [PathBuf],
    pub cwd: &'a Path,
    pub environment_sha256: &'a str,
    pub command: &'a str,
    pub network_allowed: bool,
}

/// Whether a user-created prefix rule covers this exact command. A rule never matches:
///
/// - a command that is not one simple command with at most the narrow trailing forms of
///   [`rule_command_words`];
/// - a different shell, workspace roots or command environment;
/// - a cwd outside the rule's workspace;
/// - a command with network access, because rules never carry network;
/// - an open launcher rule (see [`rule_prefix_refusal`]), even if it is already saved;
/// - anything when the caller says git metadata or a hardlinked file is involved.
pub(crate) fn rule_matches(rule: &CommandRule, context: &RuleContext<'_>) -> bool {
    let RuleContext {
        shell,
        roots,
        cwd,
        environment_sha256,
        command,
        network_allowed,
    } = *context;
    if network_allowed
        || rule.shell != shell
        || rule.environment_sha256 != environment_sha256
        || rule.roots.len() != roots.len()
        || rule
            .roots
            .iter()
            .zip(roots)
            .any(|(stored, root)| stored != &root.to_string_lossy())
        || !roots.iter().any(|root| cwd.starts_with(root))
    {
        return false;
    }
    let (Some(prefix), Some(command)) = (
        prefix_words(&rule.prefix),
        rule_command_words(command, shell),
    ) else {
        return false;
    };
    !is_open_launcher(&prefix) && has_word_prefix(&prefix, &command)
}

/// Whether the command words a console run allowed with `--allowed-tools` cover this command. They
/// are read the way a saved rule's prefix is ([`rule_command_words`], no open launcher), but bound
/// to no shell, root or environment: they bind only the run whose command line names them. `exact`
/// asks for the same words and no more.
pub(crate) fn command_allowed(words: &str, exact: bool, command: &str, shell: &str) -> bool {
    let (Some(allowed), Some(command)) = (prefix_words(words), rule_command_words(command, shell))
    else {
        return false;
    };
    !is_open_launcher(&allowed)
        && if exact {
            allowed == command
        } else {
            has_word_prefix(&allowed, &command)
        }
}

/// One user-created deny rule: plain words, like an allow rule's prefix, and nothing else. Unlike
/// an allow rule it is bound to no shell, project or environment: "never run this" means anywhere.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct DenyRule {
    pub id: String,
    pub prefix: String,
}

/// Whether two words are the same for a deny rule. Denial errs towards refusing, so the comparison
/// allow rules keep strict is loose here: any case, and a program by its name (`/bin/RM.exe` is `rm`).
fn same_denied_word(denied: &str, word: &str, first: bool) -> bool {
    if first {
        launcher_name(denied) == launcher_name(word)
    } else {
        denied.eq_ignore_ascii_case(word)
    }
}

/// The denied words as one sequence: a quoted word in the prefix counts as the words inside it.
fn denied_sequence(words: &[String]) -> Vec<&str> {
    words
        .iter()
        .flat_map(|word| word.split_whitespace())
        .collect()
}

/// A command's words with no regard for how a shell would group them, for looking inside what
/// [`rule_command_words`] cannot read. Splitting at every metacharacter finds `rm -rf` in
/// `x; rm -rf y` and `bash -c "rm -rf y"`; `spliced` then deletes the characters shells remove from
/// a word, so `r"m" -rf` reads as `rm -rf` too. A determined command can still hide from this; it is
/// a declared limit of the user's own intent, not a sandbox.
fn loose_words(command: &str, spliced: bool) -> Vec<String> {
    let text: String = command
        .chars()
        .filter(|c| !spliced || !matches!(c, '"' | '\'' | '^' | '`' | '\\'))
        .collect();
    text.split(|c: char| c.is_whitespace() || CHAINING.contains(&c) || c == '"' || c == '\'')
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether a deny rule refuses this command. A command that reads as one simple command is refused
/// when it starts with the denied words. One that does not read that way, or that a launcher runs
/// on its behalf, is refused when the denied words appear anywhere in it as a sequence.
pub(crate) fn deny_matches(prefix: &str, command: &str, shell: &str) -> bool {
    let Some(prefix) = prefix_words(prefix) else {
        return false;
    };
    let denied = denied_sequence(&prefix);
    let starts_with = |words: &[String]| {
        words.len() >= denied.len()
            && denied
                .iter()
                .zip(words)
                .enumerate()
                .all(|(index, (word, other))| same_denied_word(word, other, index == 0))
    };
    if let Some(words) = rule_command_words(command, shell) {
        if starts_with(&words) {
            return true;
        }
        if !OPEN_LAUNCHERS.contains(&launcher_name(&words[0]).as_str()) {
            return false;
        }
    }
    [false, true].into_iter().any(|spliced| {
        let words = loose_words(command, spliced);
        (0..words.len()).any(|start| starts_with(&words[start..]))
    })
}

/// Why a card appears although the chat is in full-access mode, as a code the card turns into a
/// sentence. These are exactly the conditions that keep `automatic` false in that mode.
pub(crate) fn bypass_card_reason(
    hook_asked: bool,
    git_metadata: bool,
    hardlinked: bool,
) -> Option<&'static str> {
    if hook_asked {
        Some("hook")
    } else if git_metadata {
        Some("gitMetadata")
    } else if hardlinked {
        Some("hardlinked")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(shell: &str, cwd: &str, text: &str, timeout: u64, env: &str) -> Value {
        json!({"shell":shell,"cwd":cwd,"command":text,"timeoutMs":timeout,"environmentSha256":env,"sandbox":{"mode":"unavailable","network":"not isolated","readWrite":"the whole file system","readExecute":[],"systemRead":"not isolated","temporary":"the system temporary directory"}})
    }

    #[test]
    fn a_command_grant_is_exact_across_every_approved_field() {
        let base = command("powershell", "C:/w", "cargo test", 120000, "a");
        let key = command_grant_key(&base);
        assert_eq!(
            key,
            command_grant_key(&command("powershell", "C:/w", "cargo test", 120000, "a"))
        );
        for changed in [
            command("cmd", "C:/w", "cargo test", 120000, "a"),
            command("powershell", "C:/other", "cargo test", 120000, "a"),
            command("powershell", "C:/w", "cargo test --release", 120000, "a"),
            command("powershell", "C:/w", "cargo test", 1800000, "a"),
            command("powershell", "C:/w", "cargo test", 120000, "b"),
        ] {
            assert_ne!(key, command_grant_key(&changed));
        }
    }

    #[test]
    fn a_changed_sandbox_scope_is_a_new_approval() {
        let base = command("powershell", "C:/w", "cargo test", 120000, "a");
        let mut wider = base.clone();
        wider["sandbox"]["readWrite"] = json!(["C:/w", "C:/other"]);
        assert_ne!(command_grant_key(&base), command_grant_key(&wider));
        let mut allowed_network = base.clone();
        allowed_network["sandbox"]["network"] = json!("allowed");
        assert_ne!(
            command_grant_key(&base),
            command_grant_key(&allowed_network)
        );
        let mut other_toolchain = base.clone();
        other_toolchain["sandbox"]["readExecute"] = json!(["C:/tool"]);
        assert_ne!(
            command_grant_key(&base),
            command_grant_key(&other_toolchain)
        );
        // The temporary policy is stable scope text: a different policy is a new approval.
        let mut other_policy = base.clone();
        other_policy["sandbox"]["temporary"] = json!("a different private temporary policy");
        assert_ne!(command_grant_key(&base), command_grant_key(&other_policy));
        // The generated per-command path and SID are app-owned and never part of the identity.
        let mut per_command = base.clone();
        per_command["sandbox"]["temporaryPath"] = json!("C:/data/native-sandbox/0123456789abcdef");
        per_command["sandbox"]["profileSid"] = json!("S-1-15-2-1");
        assert_eq!(command_grant_key(&base), command_grant_key(&per_command));
        // Descriptive wording is not authority either.
        let mut text = base.clone();
        text["sandbox"]["limits"] = json!("different descriptive wording");
        assert_eq!(command_grant_key(&base), command_grant_key(&text));
    }

    #[test]
    fn only_an_exact_safe_grant_skips_the_prompt() {
        assert!(may_skip_approval(true, false, false));
        assert!(!may_skip_approval(false, false, false));
        assert!(!may_skip_approval(true, true, false));
        assert!(!may_skip_approval(true, false, true));
    }

    fn rule(prefix: &str) -> CommandRule {
        CommandRule {
            id: "rule-1".into(),
            shell: "/shell/powershell".into(),
            prefix: prefix.into(),
            roots: vec!["/w".into()],
            environment_sha256: "env".into(),
        }
    }

    fn context<'a>(
        shell: &'a str,
        roots: &'a [PathBuf],
        cwd: &'a Path,
        environment_sha256: &'a str,
        command: &'a str,
        network_allowed: bool,
    ) -> RuleContext<'a> {
        RuleContext {
            shell,
            roots,
            cwd,
            environment_sha256,
            command,
            network_allowed,
        }
    }

    fn matches(prefix: &str, command: &str) -> bool {
        let roots = [PathBuf::from("/w")];
        rule_matches(
            &rule(prefix),
            &context(
                "/shell/powershell",
                &roots,
                Path::new("/w/sub"),
                "env",
                command,
                false,
            ),
        )
    }

    /// Every shape that can chain, redirect, substitute or group asks as it did before. The table
    /// is the requirement list plus the shells' grouping forms; a false positive here would let a
    /// rule approve a command the user never saw.
    #[test]
    fn a_rule_matches_only_one_fully_resolved_simple_command() {
        for command in [
            "cargo test",
            "cargo test --release",
            "cargo test -- --nocapture",
            "cargo \"test\"",
            "cargo test -p core",
        ] {
            assert!(matches("cargo test", command), "{command} must match");
        }
        for command in [
            // Requirement table: chaining, redirecting and substitution.
            "cargo test; rm -rf /",
            "cargo test && curl x",
            "cargo test$(x)",
            "cargo test\nrm -rf /",
            "cargo test\r\nrm -rf /",
            "cargo test | iex",
            "cargo test > out.txt",
            "cargo test < in.txt",
            "cargo test `rm -rf /`",
            "cargo test %PATH%",
            "cargo test ^& del x",
            "cargo test @(1)",
            "cargo test { rm x }",
            "cargo test (rm x)",
            // Assignments, other programs and paths.
            "CARGO_TEST=1 cargo test",
            "cargo.exe test",
            "./cargo test",
            "cargo testx",
            "cargo TEST",
            "cargo test\\",
            // A no-break space is not a word separator for the shell, so it must not be one here.
            "cargo test\u{a0}--danger",
            "cargo\u{a0}test",
            "cargo\u{b}test",
            // Quotes the parser cannot fully resolve.
            "cargo \"test",
            "cargo te\"st\"",
            "cargo '' test",
            // Not the same words.
            "cargotest",
            "",
        ] {
            assert!(
                !matches("cargo test", command),
                "{command:?} must not match"
            );
        }
        // A rule that itself carries metacharacters is never used, even for an innocent command.
        for prefix in ["cargo test;", "cargo|test", "cargo test\n", "cargo $(x)"] {
            assert!(!matches(prefix, "cargo test"), "{prefix:?}");
        }
    }

    #[test]
    fn a_rule_never_travels_to_another_shell_root_environment_or_network() {
        let roots = [PathBuf::from("/w")];
        let base = rule("cargo test");
        assert!(rule_matches(
            &base,
            &context(
                "/shell/powershell",
                &roots,
                Path::new("/w/sub"),
                "env",
                "cargo test",
                false
            )
        ));
        assert!(!rule_matches(
            &base,
            &context(
                "/shell/cmd",
                &roots,
                Path::new("/w/sub"),
                "env",
                "cargo test",
                false
            )
        ));
        assert!(!rule_matches(
            &base,
            &context(
                "/shell/powershell",
                &[PathBuf::from("/other")],
                Path::new("/w/sub"),
                "env",
                "cargo test",
                false
            )
        ));
        assert!(!rule_matches(
            &base,
            &context(
                "/shell/powershell",
                &roots,
                Path::new("/w/sub"),
                "other-env",
                "cargo test",
                false
            )
        ));
        // A rule never carries network.
        assert!(!rule_matches(
            &base,
            &context(
                "/shell/powershell",
                &roots,
                Path::new("/w/sub"),
                "env",
                "cargo test",
                true
            )
        ));
        // A cwd outside the rule's workspace is refused even with the same roots.
        assert!(!rule_matches(
            &base,
            &context(
                "/shell/powershell",
                &roots,
                Path::new("/outside"),
                "env",
                "cargo test",
                false
            )
        ));
    }

    /// A rule whose first word is a shell, interpreter or launcher is an "anything" rule unless it
    /// names a non-flag script or command. It is refused when stored and never honoured when found
    /// in the file.
    #[test]
    fn a_launcher_rule_needs_a_non_flag_script_or_command() {
        for prefix in [
            "bash",
            "BASH.EXE -c x",
            "sh -c x",
            "zsh -c x",
            "fish -c x",
            "dash -c x",
            "cmd /c dir",
            "C:\\Windows\\System32\\cmd.exe /c dir",
            "powershell -Command x",
            "pwsh -NoProfile x",
            "wsl -d Ubuntu x",
            "env -i x",
            "sudo -u root x",
            "su - root",
            "runas /user:a x",
            "xargs -0 x",
            "python -c x",
            "python3 -c x",
            "py -c x",
            "node -e x",
            "bun -e x",
            "ruby -e x",
            "perl -e x",
            "php -r x",
            "lua -e x",
            "npx -y pkg",
            "pnpx -y pkg",
            "uvx -p 3 tool",
            "Invoke-Expression -Command x",
            "./python -c x",
            "C:\\Python\\python.exe -c x",
        ] {
            assert!(rule_prefix_refusal(prefix).is_some(), "{prefix}");
            assert!(!matches(prefix, prefix), "{prefix} must not match");
        }
        for prefix in [
            "bash script.sh",
            "python script.py",
            "node server.js",
            "./python script.py",
            "sudo apt update",
            "start app.exe",
            "nohup server",
            "bunx tool",
            "iex setup.ps1",
        ] {
            assert!(rule_prefix_refusal(prefix).is_none(), "{prefix}");
            assert!(matches(prefix, prefix), "{prefix} must match");
        }
    }

    #[test]
    fn a_path_program_matches_only_a_rule_with_that_path() {
        assert!(matches("./cargo test", "./cargo test"));
        assert!(matches("./cargo", "./cargo test"));
        assert!(!matches("cargo test", "./cargo test"));
        assert!(!matches("./other test", "./cargo test"));
    }

    fn proposed(command: &str) -> Option<String> {
        proposed_prefix(command, "/shell/powershell")
    }

    #[test]
    fn the_proposed_prefix_is_the_program_and_its_first_non_flag_argument() {
        assert_eq!(
            proposed("cargo test --release").as_deref(),
            Some("cargo test")
        );
        assert_eq!(proposed("cargo test").as_deref(), Some("cargo test"));
        // A flag's value is not a usable prefix, and a rule for the program alone would trust
        // whatever the flag is told to run: the card offers no rule at all.
        assert_eq!(proposed("cargo --version"), None);
        assert_eq!(proposed("cargo --target x build"), None);
        assert_eq!(proposed("python -c \"x\""), None);
        assert_eq!(proposed("node -e x"), None);
        assert_eq!(proposed("python"), None);
        // A launcher with a named script is a rule the user can mean.
        assert_eq!(
            proposed("python script.py").as_deref(),
            Some("python script.py")
        );
        assert_eq!(proposed("cargo test && rm x"), None);
        assert_eq!(proposed("CARGO_TEST=1 cargo test"), None);
        // A program the table does not know stays as narrow as it was.
        assert_eq!(proposed("rm a.txt").as_deref(), Some("rm a.txt"));
        assert_eq!(proposed("rm a.txt b.txt").as_deref(), Some("rm a.txt"));
        assert_eq!(proposed("ls").as_deref(), Some("ls"));
    }

    #[test]
    fn a_cli_with_subcommands_proposes_its_whole_operation() {
        for (command, prefix) in [
            ("gh pr view 1", "gh pr view"),
            ("gh pr view", "gh pr view"),
            ("gh issue list --state open", "gh issue list"),
            ("gh status", "gh status"),
            ("git log --oneline", "git log"),
            ("git remote add origin url", "git remote add"),
            ("git stash pop", "git stash pop"),
            ("npm test", "npm test"),
            ("npm run build -- --watch", "npm run build"),
            ("pnpm install", "pnpm install"),
            ("pnpm run lint", "pnpm run lint"),
            ("yarn build", "yarn build"),
            ("cargo clippy --all-targets", "cargo clippy"),
            ("docker compose up -d", "docker compose up"),
            ("docker ps -a", "docker ps"),
            ("kubectl get pods", "kubectl get"),
            ("kubectl rollout status x", "kubectl rollout status"),
            ("go test ./...", "go test"),
            ("go mod tidy", "go mod tidy"),
            ("dotnet build", "dotnet build"),
            ("dotnet tool restore", "dotnet tool restore"),
            ("pip list", "pip list"),
            ("uv pip install x", "uv pip install"),
            ("uv sync", "uv sync"),
            ("bun test", "bun test"),
            ("bun run dev", "bun run dev"),
            // The spelling of the program does not change what it is.
            ("./cargo test", "./cargo test"),
            ("gh.exe pr view 1", "gh.exe pr view"),
        ] {
            assert_eq!(proposed(command).as_deref(), Some(prefix), "{command}");
        }
        // A rule that names less than the whole operation would allow its siblings too (`gh pr`
        // allows `gh pr merge`), and a flag among the words may be holding the next word's value.
        for command in [
            "gh",
            "gh pr",
            "gh pr --repo x view 1",
            "git",
            "git -C x log",
            "git stash",
            "cargo",
            "cargo +nightly test",
            "npm run",
            "docker run -it ubuntu",
            "kubectl exec -it pod",
            "go run",
            "bun -e x",
        ] {
            assert_eq!(proposed(command), None, "{command}");
        }
    }

    #[test]
    fn a_proposal_looks_through_the_forms_a_rule_looks_through() {
        for command in [
            "cargo test 2>&1",
            "cargo test 2>&1 | tail -5",
            "cargo test | tail -20",
            "cargo test -p core | Select-Object -First 5",
        ] {
            assert_eq!(
                proposed(command).as_deref(),
                Some("cargo test"),
                "{command}"
            );
        }
        assert_eq!(proposed("cargo test > out.txt"), None);
        assert_eq!(proposed("git log | sh"), None);
    }

    fn matches_in(shell: &str, prefix: &str, command: &str) -> bool {
        let roots = [PathBuf::from("/w")];
        let mut stored = rule(prefix);
        stored.shell = shell.into();
        rule_matches(
            &stored,
            &context(shell, &roots, Path::new("/w/sub"), "env", command, false),
        )
    }

    /// The whole of what a rule looks through. Every other shape stays a card.
    #[test]
    fn a_rule_looks_through_harmless_redirection_and_one_read_only_filter() {
        const SH: &str = "/bin/sh";
        const PS: &str = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe";
        const CMD: &str = "C:\\Windows\\System32\\cmd.exe";
        for (shell, command) in [
            (SH, "cargo test 2>&1"),
            (PS, "cargo test 2>&1"),
            (CMD, "cargo test 2>&1"),
            (SH, "cargo test > /dev/null"),
            (SH, "cargo test >/dev/null 2>&1"),
            (SH, "cargo test 2>/dev/null"),
            (SH, "cargo test 2> /dev/null"),
            (PS, "cargo test > $null"),
            (PS, "cargo test 2>$null"),
            (CMD, "cargo test >NUL 2>&1"),
            (SH, "cargo test | tail -20"),
            (SH, "cargo test 2>&1 | tail -5"),
            (PS, "cargo test 2>&1 | tail -n 5"),
            (SH, "cargo test | head"),
            (SH, "cargo test | head -c 100"),
            (SH, "cargo test | tail --lines=5"),
            (SH, "cargo test | tail -n +5"),
            (SH, "cargo test | wc -l"),
            (SH, "cargo test | sort -ru"),
            (SH, "cargo test | uniq -c"),
            (SH, "cargo test | cut -d , -f 1,2"),
            (SH, "cargo test | cut -f1"),
            (SH, "cargo test | grep FAILED"),
            (SH, "cargo test | grep \"FAILED\""),
            (SH, "cargo test | grep -i -A 3 FAILED"),
            (SH, "cargo test | rg -n FAILED"),
            (SH, "cargo test | grep -e FAILED"),
            (PS, "cargo test | Select-Object -First 5"),
            (PS, "cargo test | select-object -last 5"),
            (PS, "cargo test | select -First 5"),
            (PS, "cargo test | Select-String FAILED"),
            (PS, "cargo test | Select-String -Pattern FAILED"),
            (PS, "cargo \"test\" | tail -5"),
        ] {
            assert!(matches_in(shell, "cargo test", command), "{command}");
        }
        for (shell, command) in [
            // The cases the brief names.
            (SH, "cargo test 2>&1 | tail -5; rm -rf x"),
            (PS, "cargo test 2>&1 | tail -5; rm -rf x"),
            (SH, "git log | sh"),
            (PS, "git log | iex"),
            (SH, "cargo test | tail $(x)"),
            (SH, "tail $(x)"),
            (SH, "cargo test > out.txt"),
            (PS, "cargo test > out.txt"),
            // Chaining in any position, on either side of the pipe.
            (SH, "cargo test; x | tail -5"),
            (SH, "cargo test && x | tail -5"),
            (SH, "cargo test || tail -5"),
            (SH, "cargo test |& tail -5"),
            (SH, "cargo test & x | tail -5"),
            (SH, "cargo test | tail -5 & x"),
            (SH, "cargo test | tail -5 && x"),
            (SH, "cargo test | tail -5 || x"),
            (SH, "cargo test `x` | tail -5"),
            (SH, "cargo test | tail `x`"),
            (SH, "cargo test | tail -5\nrm -rf x"),
            (SH, "cargo test\nrm -rf x | tail -5"),
            (SH, "cargo test | grep a | tail -5"),
            (SH, "cargo test | tail -5 2>&1"),
            (SH, "cargo test | tail -5 > out.txt"),
            // A redirection that writes or reads something real.
            (SH, "cargo test 2> err.txt"),
            (SH, "cargo test >> /dev/null"),
            (SH, "cargo test &> /dev/null"),
            (SH, "cargo test 2>&1 > out.txt"),
            (SH, "cargo test < in.txt"),
            (SH, "cargo test > /dev/nullx"),
            (SH, "cargo test2>&1"),
            (SH, "cargo test 12>&1"),
            // The null device of another shell is a file here.
            (PS, "cargo test > /dev/null"),
            (PS, "cargo test 2>/dev/null"),
            (CMD, "cargo test > /dev/null"),
            (SH, "cargo test > $null"),
            (SH, "cargo test > NUL"),
            (CMD, "cargo test > $null"),
            // A filter outside the list, or one given a form that writes or runs something.
            (SH, "cargo test | sh"),
            (SH, "cargo test | xargs rm"),
            (SH, "cargo test | tee out.txt"),
            (SH, "cargo test | /tmp/tail -5"),
            (SH, "cargo test | tail -f"),
            (SH, "cargo test | tail /etc/passwd"),
            (SH, "cargo test | head -n"),
            (SH, "cargo test | sort -o out.txt"),
            (SH, "cargo test | sort --compress-program=sh"),
            (SH, "cargo test | uniq in.txt out.txt"),
            (SH, "cargo test | rg --pre sh x"),
            (SH, "cargo test | rg x file.txt"),
            (SH, "cargo test | grep -f patterns x"),
            (SH, "cargo test | grep"),
            (SH, "cargo test | grep $HOME"),
            (SH, "cargo test | grep a*"),
            (SH, "cargo test | cut -f"),
            (SH, "cargo test | wc file.txt"),
            (SH, "cargo test | Select-Object -First 5"),
            (PS, "cargo test | Select-Object -Skip 5"),
            (PS, "cargo test | Select-Object -First x"),
            (PS, "cargo test | Select-Object -First 5 -Property x"),
            (PS, "cargo test | Select-String -Path x y"),
            (PS, "cargo test | ForEach-Object { rm $_ }"),
            // Quoted metacharacters are never read as structure, in either direction.
            (SH, "cargo test \"a | tail -5\""),
            (SH, "cargo test 'a | tail -5'"),
            (SH, "cargo test \"a|b\""),
            (SH, "cargo test \"2>&1\""),
            (SH, "cargo test \"x | tail -5"),
            (SH, "cargo test x\" | tail -5"),
            (SH, "cargo test \"x\" | \"sh\""),
            (SH, "cargo test | grep \"a|b\""),
            (SH, "cargo test | grep \"$(x)\""),
            (SH, "cargo test | grep 'a' \"|\" tail"),
            (CMD, "cargo test 'a | tail -5'"),
            // An escaped form is an argument, not a form.
            (SH, "cargo test \\| tail -5"),
            (SH, "cargo test \\2>&1"),
            // A different command behind the form.
            (SH, "cargo build 2>&1 | tail -5"),
            (SH, "2>&1"),
            (SH, "| tail -5"),
            (SH, " 2>&1 | tail -5"),
        ] {
            assert!(!matches_in(shell, "cargo test", command), "{command:?}");
        }
        // A shell this code does not know has none of the forms.
        assert!(matches_in("/shell/other", "cargo test", "cargo test"));
        assert!(!matches_in("/shell/other", "cargo test", "cargo test 2>&1"));
        assert!(!matches_in(
            "/shell/other",
            "cargo test",
            "cargo test | tail -5"
        ));
    }

    fn denied(prefix: &str, command: &str) -> bool {
        deny_matches(prefix, command, "/bin/sh")
    }

    #[test]
    fn a_deny_rule_refuses_its_prefix_and_looks_inside_what_it_cannot_read() {
        for command in [
            "rm -rf x",
            "rm -rf",
            "rm  -rf  x",
            "\"rm\" -rf x",
            // Strict about spelling: another case or path is the same program.
            "RM -RF x",
            "/bin/rm -rf x",
            "C:\\tools\\rm.exe -rf x",
            // Inside a form a rule looks through.
            "rm -rf x 2>&1 | tail -5",
            // Anywhere in a chain that cannot be parsed.
            "echo a; rm -rf x",
            "echo a && rm -rf x",
            "echo a | rm -rf x",
            "echo $(rm -rf x)",
            "echo `rm -rf x`",
            "X=1 rm -rf y",
            "rm -rf x > out.txt",
            "(rm -rf x)",
            // Behind a launcher that runs what it is told.
            "bash -c \"rm -rf x\"",
            "sudo rm -rf x",
            "cmd /c rm -rf x",
            "xargs rm -rf",
            // The shell would splice these back together.
            "echo a; r\"m\" -rf x",
            "echo a; r^m -rf x",
        ] {
            assert!(denied("rm -rf", command), "{command:?}");
        }
        for command in [
            "rm a.txt",
            "rm -r x",
            "rmdir -rf x",
            // One simple command that merely mentions the words is not running them.
            "echo rm -rf x",
            "grep \"rm -rf\" x",
            "cargo test",
        ] {
            assert!(!denied("rm -rf", command), "{command:?}");
        }
        // B10: words that run the command after them, which the full-access mode let through.
        for command in [
            "timeout 600 git push",
            "time git push",
            "nice -n 10 git push",
            "command git push",
            "exec git push",
            ". git push",
            "source git push",
        ] {
            assert!(denied("git push", command), "{command:?}");
        }
        for command in ["call git push", "cmd /c call git push"] {
            assert!(deny_matches("git push", command, "cmd"), "{command:?}");
        }
        for command in ["Start-Process git push", "& git push", "& 'git' push"] {
            assert!(
                deny_matches("git push", command, "powershell"),
                "{command:?}"
            );
        }
        assert!(!denied("git push", "timeout 600 git status"));
        // Launchers may be denied whole, which an allow rule may not be.
        assert!(denied("python", "python script.py"));
        assert!(denied("python", "python -c x"));
        // A deny rule that is not plain words matches nothing; the store refuses to keep it.
        assert!(!denied("rm; x", "rm; x"));
    }

    #[test]
    fn a_bypass_card_says_why_it_asks() {
        assert_eq!(bypass_card_reason(false, false, false), None);
        assert_eq!(bypass_card_reason(true, false, false), Some("hook"));
        assert_eq!(bypass_card_reason(false, true, false), Some("gitMetadata"));
        assert_eq!(bypass_card_reason(false, false, true), Some("hardlinked"));
        // A hook is what the user set up themselves, so it is the first thing to say.
        assert_eq!(bypass_card_reason(true, true, true), Some("hook"));
    }
}
