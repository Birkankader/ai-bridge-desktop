//! `ai-bridge-office-server`: reads the command line and runs the office (docs/desktop/OFFICE.md).
//! Exit codes: 0 after a clean stop, 1 when it could not start or save, 2 for a wrong command line.

use std::io::IsTerminal;
use std::process::ExitCode;

use ai_bridge_office_server::config::{self, Command};
use tracing_subscriber::EnvFilter;

fn main() -> ExitCode {
    let args = std::env::args().skip(1);
    let config = match config::parse(args, |name| std::env::var(name).ok()) {
        Ok(Command::Run(config)) => config,
        Ok(Command::Version) => {
            println!("ai-bridge-office-server {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Ok(Command::Help) => {
            print!("{}", config::USAGE);
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("ai-bridge-office-server: {e}\n\n{}", config::USAGE);
            return ExitCode::from(2);
        }
    };

    // Colours only on a terminal: a service manager's journal or a log file would keep the codes.
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_ansi(std::io::stdout().is_terminal())
        .init();

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("ai-bridge-office-server: cannot start the runtime: {e}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(ai_bridge_office_server::run(config)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ai-bridge-office-server: {e}");
            ExitCode::FAILURE
        }
    }
}
