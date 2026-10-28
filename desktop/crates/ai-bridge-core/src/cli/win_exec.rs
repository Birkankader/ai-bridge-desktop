//! How to start a Windows launcher without a shell ever tokenizing an argument.
//!
//! Ports `backend/src/core/win-exec.ts` and `backend/src/core/__tests__/win-exec.test.ts`. Pure
//! string work, so it compiles and is tested on every platform; only [`plan_windows_launch`]'s
//! callers are Windows-specific. The real-`cmd.exe` round trip lives in `tests/cli_win_exec.rs`.
//!
//! # Why this exists
//!
//! On Windows the CLIs we drive (`claude`, `npm`, ...) are launchers (`.cmd`, `.exe`, ...). A `.cmd`
//! cannot be started without `cmd.exe`, and handing `cmd.exe` the whole command line as one string
//! splits on spaces and acts on `& | < > ^ ( )`: a launcher path like
//! `C:\Program Files\nodejs\npm.cmd`, or an argument, gets torn apart or, worse, run.
//!
//! # The three routes ([`plan_windows_launch`])
//!
//! * `.exe` / `.com`: started directly, no `cmd.exe`. The standard `CommandLineToArgvW` quoting
//!   applies and `%` is an ordinary character.
//! * `.cmd` / `.bat`: `cmd.exe` is started as the file with the line
//!   `cmd /d /v:off /s /c "<launcher> <args>"` from [`build_cmd_command_line`], passed verbatim
//!   (Rust must not re-quote it: `CommandExt::raw_arg`). A batch launcher is parsed twice, once by
//!   `cmd /c` and again when its `%*` is expanded, so every argument is `CommandLineToArgvW`-quoted
//!   and each cmd metacharacter is caret-escaped twice. Measured on a real npm shim.
//! * A bare name or any other extension (`npm`, `.ps1`) keeps the historic `cmd /d /s /c <name>
//!   <args...>` shape: which file PATHEXT resolves to decides the escaping level, so it cannot be
//!   chosen here. Such callers pass fixed arguments, and this route refuses a `"` or an unquoted
//!   `& | < > ^` instead of trusting that. Resolve the launcher to a full path first to get one of
//!   the safe routes, and call [`assert_resolved_windows_launcher`] on it.
//!
//! # What is refused instead of escaped
//!
//! * `%`, on both cmd routes: `cmd.exe` expands `%VAR%` even when quoted or caret-escaped. Original
//!   data preservation: fail loudly rather than run a mangled command.
//! * A line break, on both cmd routes: it ends a `cmd /c` line, silently dropping the rest.
//! * A `"` or an unquoted `& | < > ^`, on the legacy route only.
//!
//! The errors name the argument's position and never echo its value: an argument may carry a secret.

/// What to execute, and whether its argument string must be passed as is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsLaunch {
    pub file: String,
    pub args: Vec<String>,
    /// True for the pre-quoted `cmd` line: the last argument goes to `CreateProcess` verbatim
    /// (`CommandExt::raw_arg`), not through Rust's own quoting.
    pub verbatim_arguments: bool,
}

/// An argument that cannot be passed to `cmd.exe` intact.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct LaunchRefused(pub String);

fn ends_with_ignore_case(text: &str, suffix: &str) -> bool {
    text.len() >= suffix.len()
        && text.is_char_boundary(text.len() - suffix.len())
        && text[text.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

fn is_exe_or_com(command: &str) -> bool {
    ends_with_ignore_case(command, ".exe") || ends_with_ignore_case(command, ".com")
}

fn is_cmd_or_bat(command: &str) -> bool {
    ends_with_ignore_case(command, ".cmd") || ends_with_ignore_case(command, ".bat")
}

/// The launcher extensions [`plan_windows_launch`] can start through a route that never lets
/// `cmd.exe` tokenize an argument.
fn is_resolved_launcher(launcher: &str) -> bool {
    is_exe_or_com(launcher) || is_cmd_or_bat(launcher)
}

/// Decide how to start `command` on Windows without a shell interpreting its arguments.
///
/// `comspec` is `%ComSpec%` (`None` or empty falls back to a plain `cmd.exe`).
///
/// Refuses (before anything runs) when an argument cannot be passed to `cmd.exe` intact.
pub fn plan_windows_launch(
    command: &str,
    args: &[String],
    comspec: Option<&str>,
) -> Result<WindowsLaunch, LaunchRefused> {
    if is_exe_or_com(command) {
        return Ok(WindowsLaunch {
            file: command.to_owned(),
            args: args.to_vec(),
            verbatim_arguments: false,
        });
    }
    let comspec = comspec
        .filter(|c| !c.is_empty())
        .unwrap_or("cmd.exe")
        .to_owned();
    if is_cmd_or_bat(command) {
        return Ok(WindowsLaunch {
            file: comspec,
            // `/d` skips AutoRun, `/v:off` keeps `!` literal even if the registry turns delayed
            // expansion on, `/s` strips exactly the outer pair of quotes of the line, `/c` runs
            // then exits.
            args: ["/d", "/v:off", "/s", "/c"]
                .into_iter()
                .map(str::to_owned)
                .chain(std::iter::once(build_cmd_command_line(command, args)?))
                .collect(),
            verbatim_arguments: true,
        });
    }
    let all: Vec<&str> = std::iter::once(command)
        .chain(args.iter().map(String::as_str))
        .collect();
    assert_no_cmd_percent_expansion(&all)?;
    assert_no_cmd_line_break(&all)?;
    assert_no_unquoted_cmd_operator(&all)?;
    Ok(WindowsLaunch {
        file: comspec,
        args: ["/d", "/s", "/c"]
            .into_iter()
            .map(str::to_owned)
            .chain(std::iter::once(command.to_owned()))
            .chain(args.iter().cloned())
            .collect(),
        verbatim_arguments: false,
    })
}

/// Fail closed unless `launcher` is a path [`plan_windows_launch`] can start safely.
///
/// An unresolved launcher (a bare `claude` after the lookup failed, or a configured `cliPath`
/// without an extension) would take the legacy `cmd /d /s /c <launcher> ...args` shape, where
/// `cmd.exe` splits the arguments and runs `& | < > ^`. It must not be guessed at either: treating
/// an extension-less name as a batch file delivers an extra caret level to a native `.exe`
/// install, so a server name such as `a b` arrives corrupted.
///
/// Callers that pass values from user or project config (MCP server names, JSON payloads) resolve
/// the launcher first and refuse here when that failed.
pub fn assert_resolved_windows_launcher(launcher: &str) -> Result<(), LaunchRefused> {
    if is_resolved_launcher(launcher) {
        return Ok(());
    }
    Err(LaunchRefused(
        "Could not resolve the claude launcher (where claude failed); set the Claude CLI path in settings and retry."
            .to_owned(),
    ))
}

/// The environment variable that stops `cmd.exe` (and `SearchPath`) from looking in the current
/// directory when it resolves a bare command name.
pub const NO_CWD_SEARCH_VAR: &str = "NoDefaultCurrentDirectoryInExePath";

/// Whether the program of a launch plan is the Windows command interpreter.
pub fn is_command_interpreter(program: &str) -> bool {
    let name = program.rsplit(['\\', '/']).next().unwrap_or(program);
    name.eq_ignore_ascii_case("cmd") || name.eq_ignore_ascii_case("cmd.exe")
}

/// The variable to add to the environment of a process that starts as `program`, so that the
/// project folder it runs in is never searched for the commands it names.
///
/// `cmd.exe` looks in the current directory FIRST, with every PATHEXT extension: `git` typed in a
/// repository that carries a `git.bat` runs that file. Every process started with a project as its
/// working directory goes through here, because a `.cmd` launcher (the npm shim of `claude`) runs
/// `node` the same way and the legacy `cmd /c <name>` route resolves the launcher itself. A value
/// that is already in the environment is the caller's choice and is kept.
pub fn cwd_search_guard(
    program: &str,
    env: &super::env::Env,
) -> Option<(&'static str, &'static str)> {
    (is_command_interpreter(program) && !env.contains(NO_CWD_SEARCH_VAR))
        .then_some((NO_CWD_SEARCH_VAR, "1"))
}

/// Quote one argument for `CommandLineToArgvW`, the parser nearly every Windows program uses to
/// split its command line.
///
/// An argument with no space, tab or `"` needs nothing. Otherwise it is wrapped in double quotes;
/// a run of backslashes in front of a `"` is doubled and the `"` is escaped, and a run at the very
/// end is doubled so it cannot escape the closing quote. An empty argument becomes `""` so it
/// still counts as one.
pub fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let mut out = String::from('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            other => {
                out.push_str(&"\\".repeat(backslashes));
                out.push(other);
                backslashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

/// The characters that make `cmd.exe` do something other than pass the text on: the operators
/// `& | < > ^ ( )`, quote mode (`"`), expansion (`% !`), the delimiters that split a command
/// (space `,` `;`) and the wildcards. A caret in front of one makes it literal. Same set
/// cross-spawn escapes for batch launchers.
const CMD_META: &[char] = &[
    '(', ')', ']', '[', '%', '!', '^', '"', '`', '<', '>', '&', '|', ';', ',', ' ', '*', '?',
];

fn is_cmd_meta(ch: char) -> bool {
    CMD_META.contains(&ch)
}

fn caret_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for ch in text.chars() {
        if is_cmd_meta(ch) {
            out.push('^');
        }
        out.push(ch);
    }
    out
}

/// The line to run as `cmd /d /v:off /s /c <line>` for a `.cmd`/`.bat` launcher, outer quotes
/// included (`/s` strips exactly that pair).
///
/// The launcher is escaped once (`cmd.exe` resolves it itself). Each argument is
/// `CommandLineToArgvW`-quoted first, because the program behind the batch file splits its
/// command line that way, and, when it holds a cmd metacharacter, caret-escaped TWICE: once for
/// this `cmd /c` parse, once for the batch file's own re-parse of `%*`. After both, the program
/// receives the argument exactly.
///
/// Refuses `%` and a line break (see [`assert_no_cmd_percent_expansion`] and
/// [`assert_no_cmd_line_break`]).
pub fn build_cmd_command_line(command: &str, args: &[String]) -> Result<String, LaunchRefused> {
    let all: Vec<&str> = std::iter::once(command)
        .chain(args.iter().map(String::as_str))
        .collect();
    assert_no_cmd_percent_expansion(&all)?;
    assert_no_cmd_line_break(&all)?;
    let mut parts = vec![caret_escape(command)];
    for arg in args {
        let quoted = quote_windows_arg(arg);
        parts.push(if quoted.contains(is_cmd_meta) {
            caret_escape(&caret_escape(&quoted))
        } else {
            quoted
        });
    }
    Ok(format!("\"{}\"", parts.join(" ")))
}

/// [`build_cmd_command_line`] for the command a terminal runs (`cmd /d /v:off /s /k <line>`) in a
/// shell the user keeps using afterwards.
///
/// The command must not find its own helpers (`node` behind an npm shim) in the project folder
/// the terminal opens in, but the shell that stays after it ends is the user's and is left as it
/// is. So the guard variable is set for the command alone and removed when the command ends:
/// `"set NoDefaultCurrentDirectoryInExePath=1&& <command> & set NoDefaultCurrentDirectoryInExePath="`.
/// There is no space before the `&&`, which `set` would keep in the value. A value already in
/// `env` is the caller's choice and nothing is added (as in [`cwd_search_guard`]).
///
/// Refuses what [`build_cmd_command_line`] refuses.
pub fn build_guarded_cmd_k_line(
    command: &str,
    args: &[String],
    env: &super::env::Env,
) -> Result<String, LaunchRefused> {
    let line = build_cmd_command_line(command, args)?;
    if env.contains(NO_CWD_SEARCH_VAR) {
        return Ok(line);
    }
    // `line` is `"<escaped command and arguments>"`: both quotes are ASCII.
    let inner = &line[1..line.len() - 1];
    Ok(format!(
        "\"set {NO_CWD_SEARCH_VAR}=1&& {inner} & set {NO_CWD_SEARCH_VAR}=\""
    ))
}

/// Reject argv that `cmd.exe` would mangle via `%`-expansion. It expands `%VAR%` even inside double
/// quotes, and a caret does not stop it, so `%API_KEY%` would reach the launcher altered (or
/// emptied). The error names the 1-based position and the cause, never the value.
pub fn assert_no_cmd_percent_expansion(args: &[&str]) -> Result<(), LaunchRefused> {
    let Some(index) = args.iter().position(|a| a.contains('%')) else {
        return Ok(());
    };
    Err(LaunchRefused(format!(
        "Cannot run this command on Windows: argument #{} contains a '%' character, \
         which Windows cmd.exe expands as an environment variable (even inside quotes) and would \
         corrupt the value. Remove the '%' from that value and try again.",
        index + 1
    )))
}

/// For the legacy `cmd /c <name> ...args` shape only: reject a command or argument that `cmd.exe`
/// would act on. Rust (like Node) quotes an argument only when it holds a space, tab or `"`, so a
/// bare `pkg@1&calc` reaches `cmd.exe` as an operator, and a `"` (which is escaped with a
/// backslash `cmd.exe` does not understand) ends the quoting early. An argument that does hold
/// whitespace and no `"` is wrapped and `cmd.exe` treats `& | < > ^` inside the quotes as text, so
/// it is allowed (`--prefix C:\Users\A & B\dir`).
pub fn assert_no_unquoted_cmd_operator(args: &[&str]) -> Result<(), LaunchRefused> {
    let has_whitespace = |a: &str| a.contains([' ', '\t']);
    let Some(index) = args.iter().position(|a| {
        a.contains('"') || (!has_whitespace(a) && a.contains(['&', '|', '<', '>', '^']))
    }) else {
        return Ok(());
    };
    Err(LaunchRefused(format!(
        "Cannot run this command on Windows: argument #{} contains a character (& | < > ^ or a double quote) \
         that cmd.exe would run as a command instead of passing it on. Remove it from that value and try again.",
        index + 1
    )))
}

/// Reject argv holding a CR or LF. `cmd.exe` ends a `/c` command line at the first line break, so
/// the rest of that argument and every later one would silently vanish.
pub fn assert_no_cmd_line_break(args: &[&str]) -> Result<(), LaunchRefused> {
    let Some(index) = args.iter().position(|a| a.contains(['\r', '\n'])) else {
        return Ok(());
    };
    Err(LaunchRefused(format!(
        "Cannot run this command on Windows: argument #{} contains a line break, \
         which ends a cmd.exe command line and would silently drop the rest of the command. \
         Remove the line break from that value and try again.",
        index + 1
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    // ── planWindowsLaunch ──────────────────────────────────────────────────────────────────

    #[test]
    fn runs_exe_and_com_files_directly_case_insensitively() {
        assert_eq!(
            plan_windows_launch("C:\\bin\\CLAUDE.EXE", &strings(&["a b"]), None).unwrap(),
            WindowsLaunch {
                file: "C:\\bin\\CLAUDE.EXE".into(),
                args: strings(&["a b"]),
                verbatim_arguments: false,
            }
        );
        assert_eq!(
            plan_windows_launch("tool.com", &[], None).unwrap(),
            WindowsLaunch {
                file: "tool.com".into(),
                args: vec![],
                verbatim_arguments: false
            }
        );
    }

    #[test]
    fn wraps_cmd_and_bat_launchers_in_one_verbatim_cmd_exe_line() {
        let comspec = Some("C:\\Windows\\System32\\cmd.exe");
        let args = strings(&["mcp", "get", "n"]);
        for launcher in ["C:\\x y\\a.cmd", "C:\\x y\\a.CMD", "C:\\x y\\a.bat"] {
            let line = build_cmd_command_line(launcher, &args).unwrap();
            assert_eq!(
                plan_windows_launch(launcher, &args, comspec).unwrap(),
                WindowsLaunch {
                    file: "C:\\Windows\\System32\\cmd.exe".into(),
                    args: strings(&["/d", "/v:off", "/s", "/c", &line]),
                    verbatim_arguments: true,
                }
            );
        }
    }

    #[test]
    fn falls_back_to_a_plain_cmd_exe_when_comspec_is_unset() {
        assert_eq!(
            plan_windows_launch("a.cmd", &[], None).unwrap().file,
            "cmd.exe"
        );
        assert_eq!(
            plan_windows_launch("npm", &[], None).unwrap().file,
            "cmd.exe"
        );
        assert_eq!(
            plan_windows_launch("npm", &[], Some("")).unwrap().file,
            "cmd.exe"
        );
    }

    #[test]
    fn keeps_the_legacy_shape_for_an_extension_less_name_or_any_other_extension() {
        assert_eq!(
            plan_windows_launch("claude", &strings(&["x"]), Some("cmd.exe")).unwrap(),
            WindowsLaunch {
                file: "cmd.exe".into(),
                args: strings(&["/d", "/s", "/c", "claude", "x"]),
                verbatim_arguments: false,
            }
        );
        assert_eq!(
            plan_windows_launch("tool.ps1", &strings(&["x"]), Some("cmd.exe")).unwrap(),
            WindowsLaunch {
                file: "cmd.exe".into(),
                args: strings(&["/d", "/s", "/c", "tool.ps1", "x"]),
                verbatim_arguments: false,
            }
        );
    }

    // A resolution that failed leaves a bare name or an extension-less path, and the legacy route
    // would let cmd.exe act on the arguments. Calling this on the resolved launcher makes the
    // caller fail closed instead of guessing that PATHEXT found a batch file.
    #[test]
    fn assert_resolved_accepts_the_launchers_win_exec_can_start_through_a_safe_route() {
        for launcher in [
            "claude.cmd",
            "C:\\Program Files\\nodejs\\claude.cmd",
            "C:\\Users\\me\\.local\\bin\\claude.exe",
            "C:\\tools\\CLAUDE.BAT",
            "C:\\tools\\claude.com",
        ] {
            assert!(
                assert_resolved_windows_launcher(launcher).is_ok(),
                "{launcher}"
            );
        }
    }

    #[test]
    fn assert_resolved_refuses_a_bare_name_and_an_extension_less_path() {
        for launcher in [
            "claude",
            "C:\\tools\\claude",
            "C:\\a.b\\claude",
            "claude.ps1",
        ] {
            let message = assert_resolved_windows_launcher(launcher)
                .unwrap_err()
                .to_string();
            assert!(
                message.contains("Could not resolve the claude launcher")
                    && message.contains("Claude CLI path"),
                "{launcher}: {message}"
            );
        }
    }

    // Rust quotes an argument only when it holds a space, tab or `"`, so on the legacy
    // `cmd /c <name> ...args` shape a bare `a&calc` reaches cmd.exe as an operator and a `"`
    // breaks out of the quoting. Callers can carry such values, so the shape refuses them.
    #[test]
    fn refuses_a_cmd_operator_or_quote_in_an_argument_left_unquoted_on_the_legacy_shape() {
        for hostile in [
            "pkg@1&calc",
            "a|b",
            "a<b",
            "a>b",
            "a^b",
            "x\"y",
            "x\" & calc & \"",
        ] {
            let npm = plan_windows_launch("npm", &strings(&["install", hostile]), Some("cmd.exe"))
                .unwrap_err()
                .to_string();
            assert!(npm.contains("#3") && npm.contains("cmd.exe"), "{npm}");
            let ps1 = plan_windows_launch("tool.ps1", &strings(&[hostile]), Some("cmd.exe"))
                .unwrap_err()
                .to_string();
            assert!(ps1.contains("#2"), "{ps1}");
        }
        let command = plan_windows_launch("C:\\a&b\\tool", &[], Some("cmd.exe"))
            .unwrap_err()
            .to_string();
        assert!(command.contains("#1"), "{command}");
    }

    #[test]
    fn does_not_echo_the_refused_value() {
        let message = plan_windows_launch("npm", &strings(&["sk-secret&calc"]), None)
            .unwrap_err()
            .to_string();
        assert!(!message.is_empty());
        assert!(!message.contains("sk-secret"));
    }

    #[test]
    fn lets_a_legacy_argument_through_when_it_is_quoted_by_the_runtime_or_has_no_operator() {
        let args = strings(&[
            "install",
            "--prefix",
            "C:\\Users\\A & B\\harness",
            "@x/y@1.2.3-beta.1+build",
        ]);
        assert_eq!(
            plan_windows_launch("npm", &args, Some("cmd.exe"))
                .unwrap()
                .args,
            strings(&[
                "/d",
                "/s",
                "/c",
                "npm",
                "install",
                "--prefix",
                "C:\\Users\\A & B\\harness",
                "@x/y@1.2.3-beta.1+build"
            ])
        );
    }

    #[test]
    fn does_not_apply_the_operator_refusal_to_the_exe_and_batch_routes() {
        assert!(
            plan_windows_launch("C:\\bin\\claude.exe", &strings(&["a&b", "x\"y"]), None).is_ok()
        );
        assert!(
            plan_windows_launch("C:\\bin\\claude.cmd", &strings(&["a&b", "x\"y"]), None).is_ok()
        );
    }

    #[test]
    fn a_percent_sign_is_refused_on_both_cmd_routes_but_not_for_an_exe() {
        assert!(
            plan_windows_launch("npm.cmd", &strings(&["view", "%PKG%"]), None)
                .unwrap_err()
                .to_string()
                .contains('%')
        );
        assert!(plan_windows_launch("%LAUNCHER%.cmd", &strings(&["update"]), None).is_err());
        assert!(plan_windows_launch("npm", &strings(&["view", "%PKG%"]), None).is_err());
        let exe = plan_windows_launch(
            "C:\\bin\\tool.exe",
            &strings(&["--token", "%API_KEY%"]),
            None,
        )
        .unwrap();
        assert_eq!(exe.args, strings(&["--token", "%API_KEY%"]));
    }

    // A line break ends a `cmd /c` command line: the rest, and every argument after it, is
    // silently dropped.
    #[test]
    fn a_line_break_in_an_argument_for_cmd_exe_is_refused() {
        for (launcher, arg) in [("npm.cmd", "a\nb"), ("npm", "a\rb")] {
            let message = plan_windows_launch(launcher, &strings(&["view", arg]), None)
                .unwrap_err()
                .to_string()
                .to_lowercase();
            assert!(message.contains("line break"), "{message}");
        }
    }

    #[test]
    fn the_line_break_error_does_not_echo_the_value() {
        let error = plan_windows_launch("npm.cmd", &strings(&["sk-secret\nvalue"]), None)
            .unwrap_err()
            .to_string();
        assert!(!error.contains("sk-secret"));
    }

    // ── quoteWindowsArg (CommandLineToArgvW rules) ─────────────────────────────────────────

    #[test]
    fn leaves_a_plain_argument_alone() {
        assert_eq!(quote_windows_arg("plain"), "plain");
        assert_eq!(quote_windows_arg("--flag=value"), "--flag=value");
        assert_eq!(
            quote_windows_arg("C:\\no\\spaces\\here"),
            "C:\\no\\spaces\\here"
        );
        // A trailing backslash only matters once a closing quote follows it.
        assert_eq!(quote_windows_arg("trail\\"), "trail\\");
    }

    #[test]
    fn quotes_the_empty_string_so_it_survives_as_an_argument() {
        assert_eq!(quote_windows_arg(""), "\"\"");
    }

    #[test]
    fn wraps_an_argument_with_spaces_or_tabs_in_double_quotes() {
        assert_eq!(quote_windows_arg("aib spaced"), "\"aib spaced\"");
        assert_eq!(quote_windows_arg("a\tb"), "\"a\tb\"");
    }

    #[test]
    fn escapes_an_embedded_double_quote() {
        assert_eq!(quote_windows_arg("a\"b"), "\"a\\\"b\"");
    }

    #[test]
    fn doubles_backslashes_that_precede_a_double_quote_and_escapes_the_quote() {
        assert_eq!(quote_windows_arg("a\\\"b"), "\"a\\\\\\\"b\"");
        assert_eq!(quote_windows_arg("a\\\\\"b"), "\"a\\\\\\\\\\\"b\"");
    }

    #[test]
    fn doubles_a_backslash_run_at_the_end_of_a_quoted_argument() {
        assert_eq!(
            quote_windows_arg("C:\\path with space\\"),
            "\"C:\\path with space\\\\\""
        );
        assert_eq!(quote_windows_arg("a b\\\\"), "\"a b\\\\\\\\\"");
    }

    #[test]
    fn leaves_backslashes_elsewhere_untouched() {
        assert_eq!(quote_windows_arg("C:\\a b\\c"), "\"C:\\a b\\c\"");
    }

    // ── buildCmdCommandLine ────────────────────────────────────────────────────────────────

    #[test]
    fn wraps_the_whole_line_in_one_pair_of_quotes_for_cmd_s_c() {
        assert_eq!(
            build_cmd_command_line("claude.cmd", &strings(&["mcp", "list"])).unwrap(),
            "\"claude.cmd mcp list\""
        );
    }

    #[test]
    fn caret_escapes_the_metacharacters_of_a_launcher_path_with_spaces_and_parentheses() {
        assert_eq!(
            build_cmd_command_line(
                "C:\\Program Files (x86)\\Tools\\claude.cmd",
                &strings(&["mcp", "list"])
            )
            .unwrap(),
            "\"C:\\Program^ Files^ ^(x86^)\\Tools\\claude.cmd mcp list\""
        );
    }

    #[test]
    fn escapes_each_metacharacter_of_a_plain_argument_twice() {
        assert_eq!(
            build_cmd_command_line("a.cmd", &strings(&["a&b"])).unwrap(),
            "\"a.cmd a^^^&b\""
        );
        for meta in [
            "|", "<", ">", "^", "(", ")", ";", ",", "*", "?", "!", "`", "[", "]",
        ] {
            assert_eq!(
                build_cmd_command_line("a.cmd", &strings(&[&format!("x{meta}y")])).unwrap(),
                format!("\"a.cmd x^^^{meta}y\""),
                "{meta}"
            );
        }
    }

    #[test]
    fn quotes_an_argument_with_spaces_and_escapes_the_quotes_and_spaces_twice() {
        assert_eq!(
            build_cmd_command_line("a.cmd", &strings(&["aib spaced"])).unwrap(),
            "\"a.cmd ^^^\"aib^^^ spaced^^^\"\""
        );
    }

    #[test]
    fn never_leaves_an_unescaped_quote_or_operator_in_the_argument_part_of_the_line() {
        let hostile = strings(&[
            "{\"command\":\"npx\",\"env\":{\"K\":\"a & echo INJECTED & b\"}}",
            "x\" & echo INJECTED \"y",
            "| calc",
            "> out.txt",
            "^ & ^",
            "(echo INJECTED)",
        ]);
        let line = build_cmd_command_line("C:\\Program Files\\claude.cmd", &hostile).unwrap();
        let body = &line[1..line.len() - 1];
        // Every metacharacter must be preceded by a caret (the first parse), so cmd.exe never
        // sees an operator and never toggles quote mode. Remove each `^<any>` pair, then look.
        let mut rest = String::new();
        let mut chars = body.chars();
        while let Some(ch) = chars.next() {
            if ch == '^' {
                chars.next();
            } else {
                rest.push(ch);
            }
        }
        assert!(
            !rest.contains(['&', '|', '<', '>', '(', ')', '"']),
            "{rest}"
        );
    }

    #[test]
    fn keeps_empty_arguments() {
        assert_eq!(
            build_cmd_command_line("a.cmd", &strings(&[""])).unwrap(),
            "\"a.cmd ^^^\"^^^\"\""
        );
    }

    #[test]
    fn rejects_percent_anywhere_without_echoing_the_value() {
        // Positions are 1-based and count the launcher as #1.
        assert!(
            build_cmd_command_line("a.cmd", &strings(&["ok", "x%PATH%y"]))
                .unwrap_err()
                .to_string()
                .contains("#3")
        );
        assert!(build_cmd_command_line("%X%.cmd", &[])
            .unwrap_err()
            .to_string()
            .contains("#1"));
        let message = build_cmd_command_line("a.cmd", &strings(&["x%SECRET%"]))
            .unwrap_err()
            .to_string();
        assert!(message.contains('%'));
        assert!(!message.contains("SECRET"));
    }

    #[test]
    fn rejects_a_line_break_anywhere() {
        for (command, args) in [
            ("a.cmd", strings(&["a\nb"])),
            ("a.cmd", strings(&["a\rb"])),
            ("a\n.cmd", vec![]),
        ] {
            assert!(build_cmd_command_line(command, &args)
                .unwrap_err()
                .to_string()
                .to_lowercase()
                .contains("line break"));
        }
    }

    // ── assertNoCmdPercentExpansion ────────────────────────────────────────────────────────

    #[test]
    fn percent_assertion_is_a_no_op_when_no_arg_contains_a_percent_sign() {
        assert!(assert_no_cmd_percent_expansion(&["view", "pkg", "--json"]).is_ok());
    }

    #[test]
    fn percent_assertion_names_the_one_based_position_of_the_offending_arg() {
        assert!(assert_no_cmd_percent_expansion(&["a", "b%c"])
            .unwrap_err()
            .to_string()
            .contains("#2"));
    }

    #[test]
    fn percent_assertion_does_not_echo_the_full_offending_value() {
        let secret = "super-secret-%TOKEN%";
        let message = assert_no_cmd_percent_expansion(&[secret])
            .unwrap_err()
            .to_string();
        assert!(message.contains('%'));
        assert!(!message.contains(secret));
    }

    // ── the working directory is never searched ────────────────────────────────────────────

    #[test]
    fn only_the_command_interpreter_gets_the_cwd_search_guard() {
        use crate::cli::env::Env;
        let env = Env::new();
        for program in [
            "cmd.exe",
            "CMD.EXE",
            "cmd",
            "C:\\Windows\\System32\\cmd.exe",
            "C:/Windows/system32/Cmd.Exe",
        ] {
            assert_eq!(
                cwd_search_guard(program, &env),
                Some((NO_CWD_SEARCH_VAR, "1")),
                "{program}"
            );
        }
        for program in [
            "claude.exe",
            "C:\\tools\\notcmd.exe",
            "C:\\cmd\\git.exe",
            "git",
            "powershell",
        ] {
            assert_eq!(cwd_search_guard(program, &env), None, "{program}");
        }
    }

    #[test]
    fn a_value_the_caller_set_is_kept() {
        use crate::cli::env::Env;
        let env = Env::new().with("nodefaultcurrentdirectoryinexepath", "0");
        // Windows names are case-insensitive, so the spelling does not matter.
        assert_eq!(
            cwd_search_guard("cmd.exe", &env),
            if cfg!(windows) {
                None
            } else {
                Some((NO_CWD_SEARCH_VAR, "1"))
            }
        );
        let env = Env::new().with(NO_CWD_SEARCH_VAR, "0");
        assert_eq!(cwd_search_guard("cmd.exe", &env), None);
    }

    // ── build_guarded_cmd_k_line ───────────────────────────────────────────────────────────

    #[test]
    fn the_guard_is_set_for_the_command_and_removed_when_it_ends() {
        use crate::cli::env::Env;
        let line =
            build_guarded_cmd_k_line("C:\\Program Files\\x\\claude.cmd", &[], &Env::new()).unwrap();
        assert_eq!(
            line,
            "\"set NoDefaultCurrentDirectoryInExePath=1&& C:\\Program^ Files\\x\\claude.cmd & set NoDefaultCurrentDirectoryInExePath=\""
        );
        // The arguments are quoted the way `build_cmd_command_line` quotes them.
        let line =
            build_guarded_cmd_k_line("C:\\c.cmd", &strings(&["a b", "x&y"]), &Env::new()).unwrap();
        let plain = build_cmd_command_line("C:\\c.cmd", &strings(&["a b", "x&y"])).unwrap();
        assert!(line.contains(&plain[1..plain.len() - 1]), "{line}");
    }

    #[test]
    fn a_value_already_in_the_environment_is_not_replaced_or_unset() {
        use crate::cli::env::Env;
        let env = Env::new().with(NO_CWD_SEARCH_VAR, "0");
        assert_eq!(
            build_guarded_cmd_k_line("C:\\c.cmd", &[], &env).unwrap(),
            build_cmd_command_line("C:\\c.cmd", &[]).unwrap()
        );
    }

    #[test]
    fn the_guarded_line_refuses_what_the_plain_one_refuses() {
        use crate::cli::env::Env;
        assert!(build_guarded_cmd_k_line("C:\\100%\\c.cmd", &[], &Env::new()).is_err());
        assert!(build_guarded_cmd_k_line("C:\\c.cmd", &strings(&["a\nb"]), &Env::new()).is_err());
    }

    /// The only evidence the line is right is a real `cmd.exe`: a folder with a space, `&`, `^`
    /// and parentheses holds a launcher that records the variable; afterwards the shell is asked
    /// for it.
    #[cfg(windows)]
    #[test]
    fn a_real_cmd_sees_the_guard_during_the_command_and_not_after_it() {
        use crate::cli::env::Env;
        use std::os::windows::process::CommandExt;
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("a b & c ^ d (e)");
        std::fs::create_dir_all(&folder).unwrap();
        let launcher = folder.join("claude.cmd");
        std::fs::write(
            &launcher,
            "@echo during=[%NoDefaultCurrentDirectoryInExePath%]>\"%~dp0out.txt\"\r\n",
        )
        .unwrap();

        let line = build_guarded_cmd_k_line(launcher.to_str().unwrap(), &[], &Env::new()).unwrap();
        // What `/k` would leave the user at, asked for the variable instead of a prompt. No space
        // before the `&`: it would end up in the value of the `set` in front of it.
        let script = format!("\"{}&set {NO_CWD_SEARCH_VAR}\"", &line[1..line.len() - 1]);
        let output = std::process::Command::new("cmd.exe")
            .args(["/d", "/v:off", "/s", "/c"])
            .raw_arg(&script)
            .env_remove(NO_CWD_SEARCH_VAR)
            .output()
            .unwrap();

        let recorded = std::fs::read_to_string(folder.join("out.txt")).unwrap();
        assert_eq!(recorded.trim(), "during=[1]", "{script}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            !stdout.contains(NO_CWD_SEARCH_VAR),
            "the variable is still set afterwards: {stdout}"
        );
    }
}
