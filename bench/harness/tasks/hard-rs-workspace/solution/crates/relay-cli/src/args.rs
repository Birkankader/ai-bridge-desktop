//! The command line (see README.md).

/// The flags that set a setting, and the setting (`section.key`) each one sets.
pub const SETTING_FLAGS: &[(&str, &str)] = &[
    ("--host", "server.host"),
    ("--port", "server.port"),
    ("--backoff-ms", "delivery.backoff_ms"),
    ("--timeout-ms", "delivery.timeout_ms"),
    ("--retry-limit", "delivery.retry_limit"),
];

/// What relay was asked to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    PrintConfig,
    Send(Vec<String>),
}

/// The command line, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Args {
    /// `--config`.
    pub config: Option<String>,
    /// The flags that set a setting, in the order given: the flag, its setting and its value.
    pub settings: Vec<(String, &'static str, String)>,
    /// `--simulate-failures`.
    pub simulate_failures: Option<u32>,
    pub command: Command,
}

/// Whether the command line asks for help (before `send`, after which everything is a message).
pub fn wants_help(argv: &[String]) -> bool {
    argv.iter().take_while(|arg| *arg != "send").any(|arg| arg == "-h" || arg == "--help")
}

/// Reads the command line, without the program's name. The values of the settings are checked
/// later, when they are applied to the config.
pub fn parse(argv: &[String]) -> Result<Args, String> {
    let mut config = None;
    let mut settings = Vec::new();
    let mut simulate_failures = None;
    let mut print_config = false;
    let mut send = None;

    let mut next = 0;
    while next < argv.len() {
        let arg = argv[next].as_str();
        next += 1;
        if arg == "send" {
            send = Some(argv[next..].to_vec());
            break;
        }
        if arg == "--print-config" {
            print_config = true;
            continue;
        }

        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
            _ => (arg, None),
        };
        let setting = SETTING_FLAGS.iter().find(|(name, _)| *name == flag).map(|(_, setting)| *setting);
        if setting.is_none() && flag != "--config" && flag != "--simulate-failures" {
            return Err(if arg.starts_with('-') {
                format!("unknown option {arg}")
            } else {
                format!("unknown command {arg}")
            });
        }
        let value = match inline {
            Some(value) => value.to_string(),
            None => {
                let value = argv.get(next).ok_or_else(|| format!("{flag} needs a value"))?;
                next += 1;
                value.clone()
            }
        };

        match setting {
            Some(setting) => settings.push((flag.to_string(), setting, value)),
            None if flag == "--config" => config = Some(value),
            None => {
                let failures = value
                    .parse()
                    .map_err(|_| format!("{flag} must be a number of failures, got {value}"))?;
                simulate_failures = Some(failures);
            }
        }
    }

    let command = match (print_config, send) {
        (true, None) => Command::PrintConfig,
        (false, Some(messages)) if !messages.is_empty() => Command::Send(messages),
        (false, Some(_)) => return Err("send needs at least one message".to_string()),
        (true, Some(_)) => return Err("--print-config cannot be used with send".to_string()),
        (false, None) => return Err("give --print-config or send MESSAGE...".to_string()),
    };
    Ok(Args { config, settings, simulate_failures, command })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn every_setting_flag_names_a_setting() {
        for (flag, setting) in SETTING_FLAGS {
            assert!(relay_config::find(setting).is_some(), "{flag} sets {setting}");
        }
    }

    #[test]
    fn flags_with_and_without_equals() {
        let args = parse(&argv(&["--port", "80", "--timeout-ms=-5", "--config", "a.conf", "--print-config"])).unwrap();
        assert_eq!(args.config.as_deref(), Some("a.conf"));
        assert_eq!(
            args.settings,
            vec![
                ("--port".to_string(), "server.port", "80".to_string()),
                ("--timeout-ms".to_string(), "delivery.timeout_ms", "-5".to_string()),
            ]
        );
        assert_eq!(args.command, Command::PrintConfig);
    }

    #[test]
    fn send_takes_the_rest() {
        let args = parse(&argv(&["--simulate-failures", "2", "send", "a", "--port", "b"])).unwrap();
        assert_eq!(args.simulate_failures, Some(2));
        assert_eq!(args.command, Command::Send(argv(&["a", "--port", "b"])));
    }

    #[test]
    fn errors() {
        assert_eq!(parse(&argv(&["--print-config", "--port"])), Err("--port needs a value".into()));
        assert_eq!(parse(&argv(&["--verbose"])), Err("unknown option --verbose".into()));
        assert_eq!(parse(&argv(&[])), Err("give --print-config or send MESSAGE...".into()));
    }
}
