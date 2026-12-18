//! `relay`: delivers short messages to a relay server. See README.md.

mod args;
mod print;
mod send;

use std::path::Path;
use std::process::ExitCode;

use relay_config::Config;

/// The config file read when `--config` is not given, if it exists.
const DEFAULT_CONFIG: &str = "relay.conf";

const USAGE: &str = "\
usage: relay [OPTIONS] --print-config
       relay [OPTIONS] send MESSAGE...

options:
  --config FILE            the config file (default: relay.conf, if it exists)
  --host NAME              sets server.host
  --port N                 sets server.port
  --backoff-ms N           sets delivery.backoff_ms
  --timeout-ms N           sets delivery.timeout_ms
  --retry-limit N          sets delivery.retry_limit
  --simulate-failures N    fail every message N times instead of connecting
  --print-config           print the settings and where they came from
";

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if args::wants_help(&argv) {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match run(&argv) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(2)
        }
    }
}

fn run(argv: &[String]) -> Result<ExitCode, String> {
    let args = args::parse(argv)?;
    let config = load(&args)?;
    match &args.command {
        args::Command::PrintConfig => {
            print!("{}", print::render(&config));
            Ok(ExitCode::SUCCESS)
        }
        args::Command::Send(messages) => Ok(send::run(&config, messages, args.simulate_failures)),
    }
}

/// The settings: the config file's, then the flags on top of them, in the order given.
fn load(args: &args::Args) -> Result<Config, String> {
    let path = match &args.config {
        Some(path) => Some(path.as_str()),
        None if Path::new(DEFAULT_CONFIG).is_file() => Some(DEFAULT_CONFIG),
        None => None,
    };
    let mut config = match path {
        Some(path) => {
            let text = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
            relay_config::parse(&text).map_err(|error| format!("{path}: {error}"))?
        }
        None => Config::default(),
    };
    for (flag, setting, value) in &args.settings {
        config
            .set_from_flag(setting, value, flag)
            .map_err(|problem| format!("{flag} {problem}"))?;
    }
    Ok(config)
}
