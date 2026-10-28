//! `fake-claude`: a stand-in for the `claude` CLI, for tests that must not need a real one, a
//! network or Node (ADR section 5.5). Integration tests reach it with
//! `env!("CARGO_BIN_EXE_fake-claude")` and point the `cliPath` setting (or a spawn) at it.
//!
//! It does only what a scenario says. Nothing here knows the stream-json chat protocol: the
//! scenario writes the lines the CLI would print, and says which line it waits for on stdin. A
//! chat is a scenario that alternates `expect` (the user's line) and `emit` (the reply), see
//! "A chat" below.
//!
//! # Behaviour, in order
//!
//! 1. `--fake-sleeper <ms> [--pid-file F] [--grandchild-pid-file G]` is the helper process of the
//!    `spawn_child` step (below): it writes its pid to `F`, optionally starts one more sleeper
//!    that writes its pid to `G`, and sleeps `ms` milliseconds.
//! 2. `--fake-echo-argv <args...>` prints the arguments after it as one JSON array on stdout and
//!    exits 0. A `.cmd` launcher that runs `fake-claude --fake-echo-argv %*` shows exactly what
//!    reached the program (the Windows quoting tests).
//! 3. Otherwise it is the CLI. If `FAKE_CLAUDE_RECORD` names a file, one JSON line is appended to
//!    it first: `{"pid":N,"argv":[...],"cwd":"...","env":{...}}` (the arguments after the program,
//!    the working directory, and the whole environment it was started with). Appending, not
//!    replacing, so a test can count starts.
//! 4. `--version` anywhere in the arguments prints `$FAKE_CLAUDE_VERSION` (default
//!    `2.1.999 (Claude Code)`) and exits 0. `FAKE_CLAUDE_VERSION_DELAY_MS` makes it wait first
//!    (to overlap concurrent probes) and `FAKE_CLAUDE_VERSION_EXIT` makes it exit with that code
//!    after printing (a CLI whose `--version` fails).
//! 5. Else the scenario in the file named by `FAKE_CLAUDE_SCENARIO` is replayed. With no scenario
//!    it waits for end of file on stdin and exits 0, like a CLI with nothing to say.
//!
//! `FAKE_CLAUDE_STDIN_LOG` names a file every stdin line the scenario reads is appended to (raw),
//! as soon as it is read, so a test can see what was written even when the process is killed.
//!
//! # A scenario per working directory
//!
//! A test that starts the fake through the app cannot always set environment variables (the
//! process environment is shared by the tests of one binary). When `FAKE_CLAUDE_SCENARIO`,
//! `FAKE_CLAUDE_RECORD` or `FAKE_CLAUDE_STDIN_LOG` is not set, the fake looks in
//! `<working directory>/.fake-claude/` instead, and uses `scenario.jsonl` (when it exists),
//! `record.jsonl` and `stdin.log` (when the folder exists) from there. Each project folder of a
//! test is its own fake CLI that way. The variables win when they are set.
//!
//! # Scenario format
//!
//! JSON Lines: one JSON object per line, run top to bottom. Blank lines and lines starting with
//! `#` or `//` are ignored. When the last step is done the process exits 0, so end a scenario
//! that must stay alive with `{"sleep_ms": 600000}` (or `{"wait_stdin_eof": true}`).
//!
//! | Step | Effect |
//! |---|---|
//! | `{"emit": <json>}` | print the value as one compact JSON line on stdout |
//! | `{"emit_raw": "text"}` | print the text and a newline (a line that is not JSON) |
//! | `{"emit_bytes": N}` | print N bytes `x` with no newline (an enormous line) |
//! | `{"stderr": "text"}` | print the text and a newline on stderr |
//! | `{"expect": <object>}` | read stdin lines until one is a JSON object that contains every key of `expect` (recursively; other keys are ignored); other lines are skipped. End of input first: exit 3 |
//! | `{"sleep_ms": N}` | sleep |
//! | `{"spawn_child": {"sleep_ms": N, "pid_file": "F", "grandchild_pid_file": "G", "inherit_stdio": true}}` | start a `--fake-sleeper` child (and its own child) that outlives the step: a process tree for kill tests. With `inherit_stdio` the child keeps this process's stdout and stderr, so a reader of those pipes does not see end of file while it lives |
//! | `{"wait_stdin_eof": true}` | read stdin to the end |
//! | `{"expect_line": {"contains": "text", "else_emit_raw": "reply"}}` | read stdin lines (any text, not only JSON: a pseudo-terminal sign-in is typed, not sent as JSON) until one contains `text`; every line that does not gets `reply` printed (no newline) when `else_emit_raw` is given. End of input first: exit 3 |
//! | `{"exit": N}` | flush and exit with code N |
//!
//! `emit`, `emit_raw` and `stderr` take `"newline": false` to leave out the final newline.
//!
//! # Sections: one scenario for several commands
//!
//! A test that runs `claude mcp list` and then `claude mcp get <name>` in one project folder needs a
//! different answer for each. `{"section": {"argv_prefix": ["mcp", "get", "alpha"]}}` starts a
//! section that only runs when the arguments after the program start with that prefix (an empty
//! prefix, or none, matches every start). The steps before the first `section` run for every start.
//! The first section that matches runs until the next `section` step, and then the process exits 0:
//! later sections are never reached. A scenario without `section` steps behaves as it always did.
//!
//! A section may also name `argv_contains`: every listed argument must occur somewhere on the command
//! line. A chat that is started again is the same program with `--resume <id>` in place of
//! `--session-id <id>`, which no prefix can tell apart, so
//! `{"section": {"argv_contains": ["--resume"]}}` is how a scenario gives the restart its own script.
//!
//! Values inside `emit` (and the text of `emit_raw` / `stderr`) may use placeholders. A string that
//! is exactly one of these is replaced by the value, whatever its JSON type:
//!
//! * `"$stdin.<path>"` - a field of the last line `expect` matched, `<path>` being dotted keys and
//!   array indexes (`$stdin.request_id`, `$stdin.request.subtype`);
//! * `"$cwd"` - the working directory; `"$pid"` - this process id;
//! * `"$env.NAME"` - an environment variable (`null` when unset);
//! * `"$argv.<flag>"` - the argument after `<flag>` on the command line (`null` when absent), and
//!   `"$session"` - the id after `--session-id` or `--resume`, so a reply can name its session.
//!
//! # A chat
//!
//! What `claude -p --input-format stream-json --output-format stream-json` does for one turn, as
//! steps (the CLI prints `system/init` when it starts, reads one `user` line per turn, may ask
//! `can_use_tool` and waits for the `control_response`, and ends the turn with `result`):
//!
//! ```text
//! {"emit": {"type": "system", "subtype": "init", "session_id": "$session", "permissionMode": "default", "model": "fake"}}
//! {"expect": {"type": "user"}}
//! {"emit": {"type": "assistant", "session_id": "$session", "message": {"role": "assistant", "content": [{"type": "text", "text": "hello"}]}}}
//! {"emit": {"type": "result", "subtype": "success", "is_error": false, "session_id": "$session", "result": "hello"}}
//! {"expect": {"type": "user"}}
//! ...
//! ```
//!
//! Example: answer a `control_request`:
//!
//! ```text
//! {"expect": {"type": "control_request", "request": {"subtype": "initialize"}}}
//! {"emit": {"type": "control_response", "response": {"subtype": "success", "request_id": "$stdin.request_id", "response": {"commands": []}}}}
//! {"sleep_ms": 600000}
//! ```

use serde_json::{json, Map, Value};
use std::fs::OpenOptions;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

/// `<working directory>/.fake-claude`, when it exists.
fn local_dir() -> Option<PathBuf> {
    let dir = std::env::current_dir().ok()?.join(".fake-claude");
    dir.is_dir().then_some(dir)
}

/// The file a setting names: the environment variable, else `file` of the working directory's
/// `.fake-claude` folder.
fn configured_path(variable: &str, file: &str) -> Option<String> {
    match std::env::var(variable) {
        Ok(path) if !path.is_empty() => Some(path),
        _ => local_dir().map(|dir| dir.join(file).to_string_lossy().into_owned()),
    }
}

const DEFAULT_VERSION: &str = "2.1.999 (Claude Code)";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--fake-sleeper") => return sleeper(&args[1..]),
        Some("--fake-echo-argv") => {
            let echoed = serde_json::to_string(&args[1..]).unwrap_or_default();
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(echoed.as_bytes());
            let _ = out.flush();
            return;
        }
        _ => {}
    }

    record_start(&args);
    if args.iter().any(|a| a == "--version") {
        let version =
            std::env::var("FAKE_CLAUDE_VERSION").unwrap_or_else(|_| DEFAULT_VERSION.to_owned());
        let delay = std::env::var("FAKE_CLAUDE_VERSION_DELAY_MS")
            .ok()
            .and_then(|ms| ms.parse().ok());
        if let Some(ms) = delay {
            std::thread::sleep(Duration::from_millis(ms));
        }
        println!("{version}");
        let code = std::env::var("FAKE_CLAUDE_VERSION_EXIT")
            .ok()
            .and_then(|code| code.parse().ok())
            .unwrap_or(0);
        std::process::exit(code);
    }

    // The environment variable names the scenario; otherwise the working directory's folder does,
    // when it has one.
    let scenario = configured_path("FAKE_CLAUDE_SCENARIO", "scenario.jsonl").filter(|path| {
        std::env::var("FAKE_CLAUDE_SCENARIO").is_ok_and(|set| !set.is_empty())
            || PathBuf::from(path).is_file()
    });
    let code = match scenario {
        Some(path) => replay(&path, &args),
        None => {
            drain_stdin();
            0
        }
    };
    std::process::exit(code);
}

/// Append `line` and a newline in ONE write, so that processes appending to the same file at the
/// same time (the starts of a test) never interleave, and a reader never sees half a line.
fn append_line(path: &str, line: &str) {
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let mut bytes = Vec::with_capacity(line.len() + 1);
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\n');
        let _ = file.write_all(&bytes);
    }
}

fn record_start(args: &[String]) {
    let Some(path) = configured_path("FAKE_CLAUDE_RECORD", "record.jsonl") else {
        return;
    };
    let env: Map<String, Value> = std::env::vars()
        .map(|(k, v)| (k, Value::String(v)))
        .collect();
    let record = json!({
        "pid": std::process::id(),
        "argv": args,
        "cwd": std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default(),
        "env": env,
    });
    append_line(&path, &record.to_string());
}

fn write_pid(path: &str) {
    let _ = std::fs::write(path, std::process::id().to_string());
}

/// `--fake-sleeper <ms> [--pid-file F] [--grandchild-pid-file G]`
fn sleeper(args: &[String]) {
    let millis: u64 = args.first().and_then(|a| a.parse().ok()).unwrap_or(60_000);
    let option = |name: &str| args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone());
    if let Some(file) = option("--pid-file") {
        write_pid(&file);
    }
    if let Some(file) = option("--grandchild-pid-file") {
        if let Ok(exe) = std::env::current_exe() {
            let _ = Command::new(exe)
                .args(["--fake-sleeper", &millis.to_string(), "--pid-file", &file])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
    }
    std::thread::sleep(Duration::from_millis(millis));
}

fn drain_stdin() {
    let stdin = std::io::stdin();
    let mut line = String::new();
    while stdin
        .lock()
        .read_line(&mut line)
        .map(|n| n > 0)
        .unwrap_or(false)
    {
        log_stdin(&line);
        line.clear();
    }
}

fn log_stdin(line: &str) {
    if let Some(path) = configured_path("FAKE_CLAUDE_STDIN_LOG", "stdin.log") {
        append_line(&path, line.trim_end_matches(['\r', '\n']));
    }
}

/// Everything a step can refer to.
struct Memory {
    last_stdin: Value,
    /// The arguments after the program.
    argv: Vec<String>,
}

/// The argument after `flag`.
fn argument_after<'a>(argv: &'a [String], flag: &str) -> Option<&'a String> {
    argv.windows(2)
        .find(|pair| pair[0] == flag)
        .map(|pair| &pair[1])
}

fn lookup<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.')
        .try_fold(value, |current, key| match current {
            Value::Array(items) => key.parse::<usize>().ok().and_then(|i| items.get(i)),
            _ => current.get(key),
        })
}

fn expand(value: &Value, memory: &Memory) -> Value {
    match value {
        Value::String(text) => {
            if let Some(path) = text.strip_prefix("$stdin.") {
                return lookup(&memory.last_stdin, path)
                    .cloned()
                    .unwrap_or(Value::Null);
            }
            if let Some(name) = text.strip_prefix("$env.") {
                return std::env::var(name).map_or(Value::Null, Value::String);
            }
            if let Some(flag) = text.strip_prefix("$argv.") {
                return argument_after(&memory.argv, flag).map_or(Value::Null, |v| json!(v));
            }
            match text.as_str() {
                "$session" => argument_after(&memory.argv, "--session-id")
                    .or_else(|| argument_after(&memory.argv, "--resume"))
                    .map_or(Value::Null, |id| json!(id)),
                "$cwd" => Value::String(
                    std::env::current_dir()
                        .map(|d| d.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                ),
                "$pid" => json!(std::process::id()),
                _ => value.clone(),
            }
        }
        Value::Array(items) => Value::Array(items.iter().map(|v| expand(v, memory)).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), expand(v, memory)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Every key of `expected` is in `actual` with a matching value (objects match recursively).
fn contains(expected: &Value, actual: &Value) -> bool {
    match (expected, actual) {
        (Value::Object(want), Value::Object(have)) => want
            .iter()
            .all(|(key, value)| have.get(key).is_some_and(|got| contains(value, got))),
        _ => expected == actual,
    }
}

fn print_stdout(text: &str, newline: bool) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes());
    if newline {
        let _ = out.write_all(b"\n");
    }
    let _ = out.flush();
}

fn print_stderr(text: &str, newline: bool) {
    let mut err = std::io::stderr().lock();
    let _ = err.write_all(text.as_bytes());
    if newline {
        let _ = err.write_all(b"\n");
    }
    let _ = err.flush();
}

fn text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Run the scenario; the exit code.
fn replay(path: &str, argv: &[String]) -> i32 {
    let Ok(text) = std::fs::read_to_string(path) else {
        print_stderr(
            &format!("fake-claude: cannot read the scenario {path}"),
            true,
        );
        return 2;
    };
    let mut memory = Memory {
        last_stdin: Value::Null,
        argv: argv.to_vec(),
    };
    let stdin = std::io::stdin();
    // Sections: `skipping` while the steps belong to a section that did not match; `in_section`
    // while the steps belong to the one that did.
    let mut skipping = false;
    let mut in_section = false;
    for (number, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let Ok(Value::Object(step)) = serde_json::from_str::<Value>(line) else {
            print_stderr(
                &format!(
                    "fake-claude: scenario line {} is not a JSON object",
                    number + 1
                ),
                true,
            );
            return 2;
        };
        if let Some(condition) = step.get("section") {
            if in_section {
                // The matching section ended.
                return 0;
            }
            let matched = section_matches(&memory.argv, condition);
            skipping = !matched;
            in_section = matched;
            continue;
        }
        if skipping {
            continue;
        }
        let newline = step.get("newline") != Some(&Value::Bool(false));
        if let Some(value) = step.get("emit") {
            print_stdout(&expand(value, &memory).to_string(), newline);
        } else if let Some(value) = step.get("emit_raw") {
            print_stdout(&text_of(&expand(value, &memory)), newline);
        } else if let Some(count) = step.get("emit_bytes").and_then(Value::as_u64) {
            print_stdout(&"x".repeat(count as usize), false);
        } else if let Some(value) = step.get("stderr") {
            print_stderr(&text_of(&expand(value, &memory)), newline);
        } else if let Some(expected) = step.get("expect") {
            let mut buffer = String::new();
            loop {
                buffer.clear();
                match stdin.lock().read_line(&mut buffer) {
                    Ok(0) | Err(_) => {
                        print_stderr(
                            &format!("fake-claude: stdin ended while waiting for {expected}"),
                            true,
                        );
                        return 3;
                    }
                    Ok(_) => {
                        log_stdin(&buffer);
                        if let Ok(message) = serde_json::from_str::<Value>(buffer.trim()) {
                            if contains(expected, &message) {
                                memory.last_stdin = message;
                                break;
                            }
                        }
                    }
                }
            }
        } else if let Some(Value::Object(spec)) = step.get("expect_line") {
            let wanted = spec.get("contains").and_then(Value::as_str).unwrap_or("");
            let mut buffer = String::new();
            loop {
                buffer.clear();
                match stdin.lock().read_line(&mut buffer) {
                    Ok(0) | Err(_) => {
                        print_stderr(
                            &format!(
                                "fake-claude: stdin ended while waiting for a line with {wanted:?}"
                            ),
                            true,
                        );
                        return 3;
                    }
                    Ok(_) => {
                        log_stdin(&buffer);
                        if buffer.contains(wanted) {
                            break;
                        }
                        if let Some(reply) = spec.get("else_emit_raw") {
                            print_stdout(&text_of(&expand(reply, &memory)), false);
                        }
                    }
                }
            }
        } else if let Some(millis) = step.get("sleep_ms").and_then(Value::as_u64) {
            std::thread::sleep(Duration::from_millis(millis));
        } else if let Some(Value::Object(child)) = step.get("spawn_child") {
            spawn_child(child);
        } else if step.get("wait_stdin_eof") == Some(&Value::Bool(true)) {
            drain_stdin();
        } else if let Some(code) = step.get("exit").and_then(Value::as_i64) {
            return code as i32;
        } else {
            print_stderr(
                &format!("fake-claude: unknown step on line {}", number + 1),
                true,
            );
            return 2;
        }
    }
    0
}

/// Whether a `section` step applies to this start: the arguments begin with its `argv_prefix` (when
/// it has one) and contain every one of its `argv_contains`.
fn section_matches(argv: &[String], condition: &Value) -> bool {
    let prefix_matches = condition
        .get("argv_prefix")
        .and_then(Value::as_array)
        .is_none_or(|prefix| {
            prefix.len() <= argv.len()
                && prefix
                    .iter()
                    .zip(argv)
                    .all(|(wanted, got)| wanted.as_str() == Some(got.as_str()))
        });
    let contained = condition
        .get("argv_contains")
        .and_then(Value::as_array)
        .is_none_or(|wanted| {
            wanted.iter().all(|wanted| {
                wanted
                    .as_str()
                    .is_some_and(|wanted| argv.iter().any(|got| got == wanted))
            })
        });
    prefix_matches && contained
}

fn spawn_child(spec: &Map<String, Value>) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let millis = spec
        .get("sleep_ms")
        .and_then(Value::as_u64)
        .unwrap_or(60_000);
    let mut command = Command::new(exe);
    command
        .args(["--fake-sleeper", &millis.to_string()])
        .stdin(Stdio::null());
    if spec.get("inherit_stdio") == Some(&Value::Bool(true)) {
        command.stdout(Stdio::inherit()).stderr(Stdio::inherit());
    } else {
        command.stdout(Stdio::null()).stderr(Stdio::null());
    }
    for (key, flag) in [
        ("pid_file", "--pid-file"),
        ("grandchild_pid_file", "--grandchild-pid-file"),
    ] {
        if let Some(file) = spec.get(key).and_then(Value::as_str) {
            command.args([flag, file]);
        }
    }
    let _ = command.spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subset_matches_recursively() {
        let message = json!({ "type": "control_request", "request_id": "r1", "request": { "subtype": "initialize", "x": 1 } });
        assert!(contains(&json!({ "type": "control_request" }), &message));
        assert!(contains(
            &json!({ "request": { "subtype": "initialize" } }),
            &message
        ));
        assert!(!contains(
            &json!({ "request": { "subtype": "interrupt" } }),
            &message
        ));
        assert!(!contains(&json!({ "missing": 1 }), &message));
    }

    #[test]
    fn a_section_applies_when_the_arguments_begin_with_its_prefix() {
        let argv: Vec<String> = ["mcp", "get", "alpha"]
            .iter()
            .map(|a| (*a).to_owned())
            .collect();
        assert!(section_matches(&argv, &json!({ "argv_prefix": ["mcp"] })));
        assert!(section_matches(
            &argv,
            &json!({ "argv_prefix": ["mcp", "get", "alpha"] })
        ));
        assert!(!section_matches(
            &argv,
            &json!({ "argv_prefix": ["mcp", "list"] })
        ));
        assert!(!section_matches(
            &argv,
            &json!({ "argv_prefix": ["mcp", "get", "alpha", "more"] })
        ));
        // No prefix, or an empty one, matches every start.
        assert!(section_matches(&argv, &json!({})));
        assert!(section_matches(&argv, &json!({ "argv_prefix": [] })));
    }

    #[test]
    fn a_section_applies_when_the_arguments_contain_what_it_names() {
        let argv: Vec<String> = ["-p", "--resume", "sess-9", "--model", "opus"]
            .iter()
            .map(|a| (*a).to_owned())
            .collect();
        assert!(section_matches(
            &argv,
            &json!({ "argv_contains": ["--resume"] })
        ));
        assert!(section_matches(
            &argv,
            &json!({ "argv_contains": ["--model", "sess-9"] })
        ));
        assert!(!section_matches(
            &argv,
            &json!({ "argv_contains": ["--session-id"] })
        ));
        assert!(section_matches(&argv, &json!({ "argv_contains": [] })));
        // Both conditions must hold.
        assert!(!section_matches(
            &argv,
            &json!({ "argv_prefix": ["mcp"], "argv_contains": ["--resume"] })
        ));
        assert!(section_matches(
            &argv,
            &json!({ "argv_prefix": ["-p"], "argv_contains": ["--resume"] })
        ));
    }

    #[test]
    fn placeholders_are_replaced_with_their_json_value() {
        let memory = Memory {
            last_stdin: json!({ "request_id": "r1", "list": [10, 20], "n": 5 }),
            argv: ["-p", "--resume", "sess-9", "--model", "opus"]
                .iter()
                .map(|a| (*a).to_owned())
                .collect(),
        };
        let out = expand(
            &json!({ "id": "$stdin.request_id", "second": "$stdin.list.1", "n": "$stdin.n", "plain": "text", "gone": "$stdin.nope" }),
            &memory,
        );
        assert_eq!(
            out,
            json!({ "id": "r1", "second": 20, "n": 5, "plain": "text", "gone": null })
        );
        assert_eq!(expand(&json!("$pid"), &memory), json!(std::process::id()));
        // The session is named by whichever of the two flags the CLI was started with.
        assert_eq!(expand(&json!("$session"), &memory), json!("sess-9"));
        assert_eq!(expand(&json!("$argv.--model"), &memory), json!("opus"));
        assert_eq!(expand(&json!("$argv.--effort"), &memory), Value::Null);
    }
}
