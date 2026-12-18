//! `send`: delivering the messages, and what is printed about it (see README.md).

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::ExitCode;
use std::time::Duration;

use relay_config::Config;
use relay_core::{deliver, Policy, SendError, Sleep, Transport};

/// The delivery policy the settings of `config` make.
pub fn policy(config: &Config) -> Policy {
    Policy {
        timeout_ms: config.delivery.timeout_ms,
        backoff_ms: config.delivery.backoff_ms,
        retry_limit: config.delivery.retry_limit,
    }
}

/// Delivers `messages` one after the other, prints what happens, and returns the exit status.
/// `simulate_failures` replaces the server (`--simulate-failures`).
pub fn run(config: &Config, messages: &[String], simulate_failures: Option<u32>) -> ExitCode {
    let policy = policy(config);
    let mut seen: Vec<&str> = Vec::new();
    let mut failed = 0;
    for message in messages {
        if config.delivery.dedupe && seen.contains(&message.as_str()) {
            continue;
        }
        seen.push(message);

        let mut sleep = Announce { message, wait: simulate_failures.is_none() };
        let result = match simulate_failures {
            Some(failures) => {
                let mut transport = Reporting::new(message, Simulated { failures, calls: 0 });
                deliver(&policy, message, &mut transport, &mut sleep)
            }
            None => {
                let address = format!("{}:{}", config.server.host, config.server.port);
                let mut transport = Reporting::new(message, Tcp { address });
                deliver(&policy, message, &mut transport, &mut sleep)
            }
        };
        match result {
            Ok(delivered) => println!("{message}: delivered on attempt {}", delivered.attempts),
            Err(error) => {
                println!("{message}: {error}");
                failed += 1;
            }
        }
    }
    if failed > 0 {
        eprintln!("error: messages not delivered: {failed}");
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

/// Prints every failed attempt of the transport it wraps.
struct Reporting<'m, T> {
    message: &'m str,
    attempts: u32,
    inner: T,
}

impl<'m, T> Reporting<'m, T> {
    fn new(message: &'m str, inner: T) -> Self {
        Reporting { message, attempts: 0, inner }
    }
}

impl<T: Transport> Transport for Reporting<'_, T> {
    fn send(&mut self, message: &str, timeout_ms: u64) -> Result<(), SendError> {
        self.attempts += 1;
        let result = self.inner.send(message, timeout_ms);
        if let Err(SendError::Transient(reason) | SendError::Permanent(reason)) = &result {
            println!("{}: attempt {} failed: {reason}", self.message, self.attempts);
        }
        result
    }
}

/// Prints every pause, and waits it out unless the failures are simulated.
struct Announce<'m> {
    message: &'m str,
    wait: bool,
}

impl Sleep for Announce<'_> {
    fn sleep(&mut self, ms: u64) {
        println!("{}: waiting {ms} ms", self.message);
        if self.wait {
            std::thread::sleep(Duration::from_millis(ms));
        }
    }
}

/// `--simulate-failures`: fails `failures` times, then delivers.
struct Simulated {
    failures: u32,
    calls: u32,
}

impl Transport for Simulated {
    fn send(&mut self, _message: &str, _timeout_ms: u64) -> Result<(), SendError> {
        self.calls += 1;
        if self.calls <= self.failures {
            Err(SendError::Transient("simulated failure".to_string()))
        } else {
            Ok(())
        }
    }
}

/// The relay server: one line out, one line back.
struct Tcp {
    address: String,
}

impl Transport for Tcp {
    fn send(&mut self, message: &str, timeout_ms: u64) -> Result<(), SendError> {
        let timeout = Duration::from_millis(timeout_ms);
        let transient = |error: std::io::Error| SendError::Transient(error.to_string());
        let address = self
            .address
            .to_socket_addrs()
            .map_err(transient)?
            .next()
            .ok_or_else(|| SendError::Transient(format!("{} has no address", self.address)))?;
        let mut stream = TcpStream::connect_timeout(&address, timeout).map_err(transient)?;
        stream.set_read_timeout(Some(timeout)).map_err(transient)?;
        stream.set_write_timeout(Some(timeout)).map_err(transient)?;
        writeln!(stream, "{message}").map_err(transient)?;
        let mut reply = String::new();
        BufReader::new(stream).read_line(&mut reply).map_err(transient)?;
        match reply.trim_end() {
            "OK" => Ok(()),
            reply => match reply.strip_prefix("REJECTED ") {
                Some(reason) => Err(SendError::Permanent(reason.to_string())),
                None => Err(SendError::Transient(format!("unexpected reply {reply:?}"))),
            },
        }
    }
}
