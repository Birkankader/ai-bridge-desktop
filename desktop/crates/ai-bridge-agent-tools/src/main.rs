//! ai-bridge-agent-tools - helper processes the app starts next to a chat.
//!
//! Replaces `agent-tools.mjs` of the Node backend, with the same subcommands and flags:
//!
//! ```text
//! ai-bridge-agent-tools computer-use-mcp [--text-screenshots]
//!     A stdio MCP server exposing screenshot / mouse / keyboard tools, and when adb is found the tools
//!     of an Android emulator or device. --text-screenshots: for a model that does not read images,
//!     screenshots come back as a text description.
//!
//! ai-bridge-agent-tools voice-control
//!     The same computer for the app's voice control, a private protocol between the two: looks as
//!     data, single steps, and what the user does with the mouse and keyboard meanwhile.
//!
//! ai-bridge-agent-tools turkish-speech <engine folder> <model folder>
//!     The Turkish speech model of the app's voice control: recordings in, their words out.
//!
//! ai-bridge-agent-tools launch-test-app TEST_ID PROFILE_ROOT [MODE ...] ABSOLUTE_EXE [ARG ...]
//!     Windows only. The agent's command tool launches the test executable on the desktop
//!     returned by prepare_app_test, with the command's existing permissions.
//!
//! ai-bridge-agent-tools web-mcp [--text-screenshots]
//!     A stdio MCP server with web page and shader tools in a headless Chrome or Edge.
//!
//! ai-bridge-agent-tools acp-bridge --harness <id> [claude flags...]
//!     Runs a third-party agent over the Agent Client Protocol while speaking the Claude CLI's
//!     stream-json protocol on stdio (the app starts it in place of `claude`).
//!
//! ai-bridge-agent-tools run [claude -p flags...] [prompt]
//!     The built-in agent from a console, in the data folder and journal of the app, with the command
//!     line of `claude -p` (`--help` lists it). The answer, one result object or every engine event as
//!     a JSON line goes to stdout; the chat's id and what was declined go to stderr. Exit codes: 0
//!     completed, 1 did not, 2 a wrong command line. The `aib` command is this subcommand: the
//!     installer's `bin/aib` launcher runs it, and this program run under the name `aib` (a link) is it.
//!
//! ai-bridge-agent-tools review --cwd <checkout> --base <commit> --reviews <file> [...]
//!     The app's review of a pull request on a change in a local Git repository, printed as JSON: what
//!     the review benchmark (`bench/review`) measures. Never started by the app.
//! ```
//!
//! The first three run as their own child processes, under the same supervision (job object, process group) as the CLI
//! it stands beside. The protocol is on stdin and stdout, so nothing else may print there: diagnostics
//! go to stderr.

use std::sync::Arc;
use std::time::Duration;

use ai_bridge_agent_tools::computer_use::{
    android::Android, create_driver, ComputerUse, LiveControl,
};
use ai_bridge_agent_tools::mcp::serve;
use ai_bridge_agent_tools::stop::stop_requested;
use ai_bridge_agent_tools::web::{WebTools, WebToolsOptions};
use tokio::io::BufReader;

/// How long the requests still running when stdin ends are given to answer. The client that closes stdin is
/// going away, so this is short; it lets the last answer out after a client's final request.
const DRAIN: Duration = Duration::from_secs(2);

/// The same for the web server, whose first call starts a browser: that takes up to 20 s for the
/// browser to say where it listens and up to 30 s for it to answer, and stopping it halfway would
/// leave a browser nobody owns. A call that is not a start takes the time it takes, up to this.
const WEB_DRAIN: Duration = Duration::from_secs(60);

const USAGE: &str =
    "usage: ai-bridge-agent-tools <acp-bridge|computer-use-mcp|voice-control|turkish-speech|web-mcp|run|review> [...]";

async fn run_computer_use(text_screenshots: bool) -> i32 {
    let driver = match create_driver() {
        Ok(driver) => driver,
        Err(error) => {
            eprintln!("[agent-tools] {error}");
            return 1;
        }
    };
    let android = Android::discover(&ai_bridge_core::cli::Env::from_process());
    let server = Arc::new(ComputerUse::new(driver, text_screenshots).with_android(android));
    let code = tokio::select! {
        result = serve(server.clone(), BufReader::new(tokio::io::stdin()), tokio::io::stdout(), DRAIN) => match result {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("[agent-tools] {error}");
                1
            }
        },
        () = stop_requested() => 0,
    };
    server.close();
    code
}

async fn run_voice_control() -> i32 {
    let driver = match create_driver() {
        Ok(driver) => driver,
        Err(error) => {
            eprintln!("[agent-tools] {error}");
            return 1;
        }
    };
    let server = Arc::new(LiveControl::new(driver));
    let code = tokio::select! {
        result = serve(server.clone(), BufReader::new(tokio::io::stdin()), tokio::io::stdout(), Duration::ZERO) => i32::from(result.is_err()),
        () = stop_requested() => 0,
    };
    // Nothing stays held down and nothing stays drawn once the app lets go.
    server.close();
    code
}

async fn run_web(text_screenshots: bool) -> i32 {
    let tools = Arc::new(WebTools::new(WebToolsOptions {
        text_screenshots,
        ..Default::default()
    }));
    let code = tokio::select! {
        result = serve(tools.clone(), BufReader::new(tokio::io::stdin()), tokio::io::stdout(), WEB_DRAIN) => match result {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("[agent-tools] {error}");
                1
            }
        },
        () = stop_requested() => 0,
    };
    // The browser is asked to close; if it takes more than 5 seconds it is ended outright.
    if tokio::time::timeout(Duration::from_secs(5), tools.close())
        .await
        .is_err()
    {
        tools.kill();
    }
    code
}

/// Whether this program was started under the name `aib`, as a link to it is.
fn started_as_aib() -> bool {
    std::env::args_os()
        .next()
        .as_deref()
        .and_then(|program| std::path::Path::new(program).file_stem())
        .is_some_and(|stem| stem.eq_ignore_ascii_case("aib"))
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if started_as_aib() {
        // The chat's own helpers (the computer-use and web servers) are this program under its own
        // name: where a link points, not where it is.
        if std::env::var_os(ai_bridge_core::harness::launch::AGENT_TOOLS_ENV).is_none() {
            if let Ok(program) = std::env::current_exe().and_then(std::fs::canonicalize) {
                std::env::set_var(ai_bridge_core::harness::launch::AGENT_TOOLS_ENV, program);
            }
        }
        std::process::exit(ai_bridge_agent_tools::headless::run(&args).await);
    }
    let Some((tool, rest)) = args.split_first() else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };
    let text_screenshots = rest.iter().any(|arg| arg == "--text-screenshots");
    let code = match tool.as_str() {
        #[cfg(windows)]
        "launch-test-app" => match ai_bridge_agent_tools::computer_use::app_test::launch(rest) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("{error}");
                1
            }
        },
        ai_bridge_agent_tools::browser_tab::ORIGIN => {
            match ai_bridge_agent_tools::browser_tab::run_host().await {
                Ok(()) => 0,
                Err(error) => {
                    eprintln!("[browser-tab] {error}");
                    1
                }
            }
        }
        "acp-bridge" => ai_bridge_agent_tools::acp::run(rest).await,
        "computer-use-mcp" => run_computer_use(text_screenshots).await,
        "voice-control" => run_voice_control().await,
        "turkish-speech" => ai_bridge_agent_tools::turkish_speech::run(rest),
        "web-mcp" => run_web(text_screenshots).await,
        "run" => ai_bridge_agent_tools::headless::run(rest).await,
        "review" => ai_bridge_agent_tools::review::run(rest).await,
        _ => {
            eprintln!("{USAGE}");
            2
        }
    };
    // A read of stdin may still be blocked in a helper thread; leave without waiting for it.
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    // The first call of the web server starts a browser (20 s to say where it listens, 30 s to
    // answer); the end of stdin must not stop it halfway, which leaves a browser nobody owns.
    #[test]
    fn the_web_server_waits_for_a_browser_that_is_starting() {
        assert!(WEB_DRAIN >= Duration::from_secs(20 + 30));
        assert!(WEB_DRAIN > DRAIN);
    }
}
