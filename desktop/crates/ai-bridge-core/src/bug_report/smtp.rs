//! A small SMTP client: one message to a mail server inside the company, no password.
//!
//! The conversation is RFC 5321's: the greeting, `EHLO` (`HELO` when a very old server refuses
//! it), `STARTTLS` when the server offers it, `MAIL FROM`, one `RCPT TO` a recipient, `DATA` and
//! `QUIT`. TLS is used whenever the server offers it and the certificate is checked against the
//! roots the system trusts (the platform verifier, so a company CA in the Windows store counts); a
//! certificate that does not hold fails the send, it never falls back to plain text. A server that
//! offers no `STARTTLS` gets the message in plain text, as an internal relay on port 25 expects.
//!
//! Nothing here authenticates: the reports go to a recipient of the company's own mail system from
//! inside its network, which a mail server accepts without a password.

use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::timeout;

/// How long the connection may take to open.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the server may take to answer one command.
const REPLY_TIMEOUT: Duration = Duration::from_secs(60);
/// How long the server may take to accept the message once it is sent (scanning, queueing).
const DATA_TIMEOUT: Duration = Duration::from_secs(120);
/// The longest reply line read; RFC 5321 says 512, servers write longer greetings.
const MAX_LINE: usize = 4096;
/// The most lines one reply may have.
const MAX_LINES: usize = 200;

/// Where the message goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub host: String,
    pub port: u16,
}

/// The message and who it is from and to. `data` is the whole RFC 5322 message with CRLF line
/// ends and without the final `.` line, which [`send`] adds.
#[derive(Debug, Clone)]
pub struct Mail {
    pub from: String,
    pub to: Vec<String>,
    pub data: Vec<u8>,
}

/// Why a message was not sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    /// The server could not be reached: no name, no route, a refused connection or a timeout.
    Unreachable(String),
    /// The server offered TLS and the handshake or its certificate failed.
    Tls(String),
    /// The server answered a command with a failure code.
    Rejected { code: u16, text: String },
    /// The server said it takes no message this large.
    TooLarge { limit: u64 },
    /// The server said something that is not SMTP.
    Protocol(String),
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreachable(detail) => {
                write!(f, "the mail server could not be reached: {detail}")
            }
            Self::Tls(detail) => write!(f, "TLS with the mail server failed: {detail}"),
            Self::Rejected { code, text } => write!(f, "the mail server answered {code} {text}"),
            Self::TooLarge { limit } => {
                write!(f, "the mail server takes messages of at most {limit} bytes")
            }
            Self::Protocol(detail) => write!(f, "the mail server's answer is not SMTP: {detail}"),
        }
    }
}

/// One reply: its code and its lines' texts, without the code.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reply {
    code: u16,
    lines: Vec<String>,
}

impl Reply {
    fn text(&self) -> String {
        self.lines.join(" ").trim().to_owned()
    }

    fn rejected(&self) -> SendError {
        SendError::Rejected {
            code: self.code,
            text: self.text(),
        }
    }
}

/// What `EHLO` said the server can do, as upper-case keywords with their parameters.
#[derive(Debug, Clone, Default)]
struct Extensions {
    lines: Vec<String>,
}

impl Extensions {
    fn from_reply(reply: &Reply) -> Self {
        // The first line is the greeting of the EHLO reply, the rest are extensions.
        Self {
            lines: reply
                .lines
                .iter()
                .skip(1)
                .map(|line| line.trim().to_ascii_uppercase())
                .collect(),
        }
    }

    fn has(&self, keyword: &str) -> bool {
        self.lines
            .iter()
            .any(|line| line.split_whitespace().next() == Some(keyword))
    }

    /// The `SIZE` limit, when the server gave one other than 0 (no limit).
    fn size_limit(&self) -> Option<u64> {
        self.lines.iter().find_map(|line| {
            let mut words = line.split_whitespace();
            if words.next() != Some("SIZE") {
                return None;
            }
            words.next()?.parse::<u64>().ok().filter(|limit| *limit > 0)
        })
    }
}

struct Session<S> {
    stream: BufReader<S>,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Session<S> {
    fn new(stream: S) -> Self {
        Self {
            stream: BufReader::new(stream),
        }
    }

    async fn read_reply(&mut self, wait: Duration) -> Result<Reply, SendError> {
        timeout(wait, self.read_reply_now())
            .await
            .map_err(|_| SendError::Unreachable("the server stopped answering".to_owned()))?
    }

    async fn read_reply_now(&mut self) -> Result<Reply, SendError> {
        let mut code = None;
        let mut lines = Vec::new();
        loop {
            let mut raw = Vec::new();
            let read = (&mut self.stream)
                .take(MAX_LINE as u64 + 1)
                .read_until(b'\n', &mut raw)
                .await
                .map_err(|error| SendError::Unreachable(error.to_string()))?;
            if read == 0 {
                return Err(SendError::Unreachable(
                    "the server closed the connection".to_owned(),
                ));
            }
            if raw.len() > MAX_LINE {
                return Err(SendError::Protocol("a reply line is too long".to_owned()));
            }
            let line = String::from_utf8_lossy(&raw);
            let line = line.trim_end_matches(['\r', '\n']);
            let (this_code, more, text) = parse_line(line)?;
            if code.is_some_and(|code| code != this_code) {
                return Err(SendError::Protocol(format!(
                    "a reply changed its code: {line}"
                )));
            }
            code = Some(this_code);
            lines.push(text.to_owned());
            if !more {
                return Ok(Reply {
                    code: this_code,
                    lines,
                });
            }
            if lines.len() >= MAX_LINES {
                return Err(SendError::Protocol("a reply has too many lines".to_owned()));
            }
        }
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        let stream = self.stream.get_mut();
        timeout(REPLY_TIMEOUT, async {
            stream.write_all(bytes).await?;
            stream.flush().await
        })
        .await
        .map_err(|_| SendError::Unreachable("the server stopped reading".to_owned()))?
        .map_err(|error| SendError::Unreachable(error.to_string()))
    }

    /// Send one command line and read its reply.
    async fn command(&mut self, line: &str, wait: Duration) -> Result<Reply, SendError> {
        self.write(format!("{line}\r\n").as_bytes()).await?;
        self.read_reply(wait).await
    }

    /// Send a command that must answer `want` (or, for `want` 250, any 2xx).
    async fn expect(&mut self, line: &str, want: u16) -> Result<Reply, SendError> {
        let reply = self.command(line, REPLY_TIMEOUT).await?;
        if reply.code == want || (want == 250 && (200..300).contains(&reply.code)) {
            Ok(reply)
        } else {
            Err(reply.rejected())
        }
    }

    /// `EHLO`, and `HELO` when the server does not know `EHLO`.
    async fn hello(&mut self, name: &str) -> Result<Extensions, SendError> {
        let reply = self.command(&format!("EHLO {name}"), REPLY_TIMEOUT).await?;
        if (200..300).contains(&reply.code) {
            return Ok(Extensions::from_reply(&reply));
        }
        if matches!(reply.code, 500 | 502) {
            self.expect(&format!("HELO {name}"), 250).await?;
            return Ok(Extensions::default());
        }
        Err(reply.rejected())
    }

    /// Everything after the hello: the envelope, the message, and goodbye.
    async fn deliver(&mut self, extensions: &Extensions, mail: &Mail) -> Result<(), SendError> {
        let data = dot_stuffed(&mail.data);
        if let Some(limit) = extensions.size_limit() {
            if data.len() as u64 > limit {
                return Err(SendError::TooLarge { limit });
            }
        }
        let size = if extensions.has("SIZE") {
            format!(" SIZE={}", data.len())
        } else {
            String::new()
        };
        self.expect(&format!("MAIL FROM:<{}>{size}", mail.from), 250)
            .await?;
        for to in &mail.to {
            self.expect(&format!("RCPT TO:<{to}>"), 250).await?;
        }
        self.expect("DATA", 354).await?;
        self.write(&data).await?;
        let accepted = self.read_reply(DATA_TIMEOUT).await?;
        if !(200..300).contains(&accepted.code) {
            return Err(accepted.rejected());
        }
        // The message is the server's now; a goodbye that goes wrong changes nothing.
        let _ = self.command("QUIT", Duration::from_secs(5)).await;
        Ok(())
    }

    fn into_inner(self) -> Result<S, SendError> {
        // Bytes the server sent before the TLS handshake would be read as if they came over TLS
        // (the STARTTLS injection of CVE-2011-0411): refuse them.
        if !self.stream.buffer().is_empty() {
            return Err(SendError::Protocol(
                "the server sent data before the TLS handshake".to_owned(),
            ));
        }
        Ok(self.stream.into_inner())
    }
}

/// `250-text` or `250 text` (or a bare `250`): the code, whether more lines follow, the text.
fn parse_line(line: &str) -> Result<(u16, bool, &str), SendError> {
    let bad = || SendError::Protocol(format!("not a reply line: {line}"));
    let code = line.get(..3).ok_or_else(bad)?;
    if !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    let code: u16 = code.parse().map_err(|_| bad())?;
    if !(200..600).contains(&code) {
        return Err(bad());
    }
    match line.as_bytes().get(3) {
        None => Ok((code, false, "")),
        Some(b'-') => Ok((code, true, &line[4..])),
        Some(b' ') => Ok((code, false, &line[4..])),
        Some(_) => Err(bad()),
    }
}

/// The message as `DATA` sends it: every line that starts with `.` gets another, the lines end in
/// CRLF, and the `.` line ends it.
fn dot_stuffed(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    let mut line_start = true;
    let mut previous = 0u8;
    for &byte in data {
        if line_start && byte == b'.' {
            out.push(b'.');
        }
        // A bare LF becomes CRLF, as SMTP has no other line end.
        if byte == b'\n' && previous != b'\r' {
            out.push(b'\r');
        }
        out.push(byte);
        line_start = byte == b'\n';
        previous = byte;
    }
    if !line_start {
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b".\r\n");
    out
}

/// The name this computer gives in `EHLO`: its own name when the system has one that is a valid
/// host name, else `localhost`.
fn hello_name() -> String {
    let name = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_default();
    let name = name.trim();
    let valid = !name.is_empty()
        && name.len() <= 63
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
    if valid {
        name.to_ascii_lowercase()
    } else {
        "localhost".to_owned()
    }
}

/// Send `mail` to `server`.
pub async fn send(server: &Server, mail: &Mail) -> Result<(), SendError> {
    let tcp = timeout(
        CONNECT_TIMEOUT,
        TcpStream::connect((server.host.as_str(), server.port)),
    )
    .await
    .map_err(|_| SendError::Unreachable("the connection timed out".to_owned()))?
    .map_err(|error| SendError::Unreachable(error.to_string()))?;
    send_over(tcp, &server.host, mail).await
}

/// The conversation over a connection that is open.
async fn send_over(tcp: TcpStream, host: &str, mail: &Mail) -> Result<(), SendError> {
    let name = hello_name();
    let mut plain = Session::new(tcp);
    let greeting = plain.read_reply(REPLY_TIMEOUT).await?;
    if greeting.code != 220 {
        return Err(greeting.rejected());
    }
    let extensions = plain.hello(&name).await?;
    if !extensions.has("STARTTLS") {
        return plain.deliver(&extensions, mail).await;
    }
    plain.expect("STARTTLS", 220).await?;
    let tcp = plain.into_inner()?;
    let tls = start_tls(tcp, host).await?;
    let mut secure = Session::new(tls);
    // RFC 3207: what the server said before TLS is forgotten, and asked again.
    let extensions = secure.hello(&name).await?;
    secure.deliver(&extensions, mail).await
}

async fn start_tls(
    tcp: TcpStream,
    host: &str,
) -> Result<tokio_rustls::client::TlsStream<TcpStream>, SendError> {
    use rustls_platform_verifier::ConfigVerifierExt as _;
    crate::user_env::http::ensure_crypto_provider();
    let config = rustls::ClientConfig::with_platform_verifier()
        .map_err(|error| SendError::Tls(error.to_string()))?;
    let name = rustls::pki_types::ServerName::try_from(host.to_owned())
        .map_err(|error| SendError::Tls(error.to_string()))?;
    let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::new(config));
    timeout(REPLY_TIMEOUT, connector.connect(name, tcp))
        .await
        .map_err(|_| SendError::Tls("the handshake timed out".to_owned()))?
        .map_err(|error| SendError::Tls(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    /// A mail server that answers from a script: for each line it reads, the first rule whose
    /// prefix matches gives the reply. It records every line it read, and the message data.
    struct FakeServer {
        server: Server,
        heard: Arc<Mutex<Vec<String>>>,
    }

    async fn fake_server(
        ehlo: &'static str,
        rules: Vec<(&'static str, &'static str)>,
    ) -> FakeServer {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let log = heard.clone();
        tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let (read, mut write) = socket.into_split();
            let mut lines = BufReader::new(read).lines();
            write
                .write_all(b"220 posta.test ESMTP ready\r\n")
                .await
                .unwrap();
            let mut in_data = false;
            while let Ok(Some(line)) = lines.next_line().await {
                log.lock().unwrap().push(line.clone());
                if in_data {
                    if line == "." {
                        in_data = false;
                        write
                            .write_all(b"250 2.0.0 queued as 1234\r\n")
                            .await
                            .unwrap();
                    }
                    continue;
                }
                let reply = if line.starts_with("EHLO") {
                    ehlo.to_owned()
                } else if let Some((_, reply)) =
                    rules.iter().find(|(prefix, _)| line.starts_with(prefix))
                {
                    if line == "STARTTLS" {
                        // This fake speaks no TLS: it says yes and hangs up.
                        write.write_all(reply.as_bytes()).await.unwrap();
                        break;
                    }
                    (*reply).to_owned()
                } else if line == "DATA" {
                    in_data = true;
                    "354 go ahead\r\n".to_owned()
                } else if line == "QUIT" {
                    write.write_all(b"221 bye\r\n").await.unwrap();
                    break;
                } else {
                    "250 ok\r\n".to_owned()
                };
                write.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        FakeServer {
            server: Server {
                host: "127.0.0.1".to_owned(),
                port,
            },
            heard,
        }
    }

    fn mail(data: &str) -> Mail {
        Mail {
            from: "ada@example.com".to_owned(),
            to: vec![
                "dev@example.com".to_owned(),
                "qa@example.com".to_owned(),
            ],
            data: data.as_bytes().to_vec(),
        }
    }

    #[tokio::test]
    async fn sends_the_envelope_and_the_message_and_says_goodbye() {
        let fake = fake_server(
            "250-posta.test hello\r\n250-SIZE 1000\r\n250 8BITMIME\r\n",
            vec![],
        )
        .await;
        send(
            &fake.server,
            &mail("Subject: x\r\n\r\nhello\r\n.dot line\r\n"),
        )
        .await
        .unwrap();
        let heard = fake.heard.lock().unwrap().clone();
        assert!(heard[0].starts_with("EHLO "), "{heard:?}");
        assert!(
            heard[1].starts_with("MAIL FROM:<ada@example.com> SIZE="),
            "{heard:?}"
        );
        assert_eq!(heard[2], "RCPT TO:<dev@example.com>");
        assert_eq!(heard[3], "RCPT TO:<qa@example.com>");
        assert_eq!(heard[4], "DATA");
        assert_eq!(&heard[5..9], ["Subject: x", "", "hello", "..dot line"]);
        assert_eq!(heard[9], ".");
        assert_eq!(heard[10], "QUIT");
    }

    #[tokio::test]
    async fn a_refused_recipient_is_the_server_answer() {
        let fake = fake_server(
            "250 posta.test\r\n",
            vec![("RCPT TO:<qa@", "550 5.1.1 User unknown\r\n")],
        )
        .await;
        let error = send(&fake.server, &mail("x\r\n")).await.unwrap_err();
        assert_eq!(
            error,
            SendError::Rejected {
                code: 550,
                text: "5.1.1 User unknown".to_owned()
            }
        );
        // Nothing of the message went out.
        assert!(!fake.heard.lock().unwrap().iter().any(|line| line == "DATA"));
    }

    #[tokio::test]
    async fn a_message_over_the_size_limit_is_not_sent() {
        let fake = fake_server("250-posta.test\r\n250 SIZE 10\r\n", vec![]).await;
        let error = send(&fake.server, &mail("a message longer than ten bytes\r\n"))
            .await
            .unwrap_err();
        assert_eq!(error, SendError::TooLarge { limit: 10 });
        assert!(!fake
            .heard
            .lock()
            .unwrap()
            .iter()
            .any(|line| line.starts_with("MAIL")));
    }

    #[tokio::test]
    async fn an_old_server_gets_helo() {
        let fake = fake_server("502 command not implemented\r\n", vec![]).await;
        send(&fake.server, &mail("x\r\n")).await.unwrap();
        let heard = fake.heard.lock().unwrap().clone();
        assert!(heard[1].starts_with("HELO "), "{heard:?}");
        // No SIZE without EHLO.
        assert_eq!(heard[2], "MAIL FROM:<ada@example.com>");
    }

    #[tokio::test]
    async fn starttls_is_used_when_offered_and_a_failed_handshake_fails_the_send() {
        // The fake says yes to STARTTLS and then speaks no TLS: the send must fail, and must not
        // go on in plain text.
        let fake = fake_server(
            "250-posta.test\r\n250 STARTTLS\r\n",
            vec![("STARTTLS", "220 2.0.0 ready to start TLS\r\n")],
        )
        .await;
        let error = send(&fake.server, &mail("x\r\n")).await.unwrap_err();
        assert!(matches!(error, SendError::Tls(_)), "{error:?}");
        let heard = fake.heard.lock().unwrap().clone();
        assert_eq!(
            heard.last().map(String::as_str),
            Some("STARTTLS"),
            "{heard:?}"
        );
    }

    #[tokio::test]
    async fn a_server_that_is_not_there_is_unreachable() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let server = Server {
            host: "127.0.0.1".to_owned(),
            port,
        };
        let error = send(&server, &mail("x\r\n")).await.unwrap_err();
        assert!(matches!(error, SendError::Unreachable(_)), "{error:?}");
    }

    #[test]
    fn reply_lines_are_parsed() {
        assert_eq!(parse_line("250-SIZE 10").unwrap(), (250, true, "SIZE 10"));
        assert_eq!(parse_line("250 ok").unwrap(), (250, false, "ok"));
        assert_eq!(parse_line("354").unwrap(), (354, false, ""));
        assert!(parse_line("HTTP/1.1 400").is_err());
        assert!(parse_line("2500 x").is_err());
        assert!(parse_line("150 x").is_err());
    }

    #[test]
    fn dot_stuffing_doubles_leading_dots_and_ends_the_message() {
        assert_eq!(dot_stuffed(b"a\r\n.b\r\n"), b"a\r\n..b\r\n.\r\n");
        assert_eq!(dot_stuffed(b"a\nb"), b"a\r\nb\r\n.\r\n");
        assert_eq!(dot_stuffed(b".\r\n"), b"..\r\n.\r\n");
    }

    #[test]
    fn extensions_read_size_and_keywords() {
        let reply = Reply {
            code: 250,
            lines: vec![
                "posta hello".into(),
                "size 35882577".into(),
                "STARTTLS".into(),
                "AUTH LOGIN".into(),
            ],
        };
        let ext = Extensions::from_reply(&reply);
        assert!(ext.has("STARTTLS"));
        assert!(ext.has("SIZE"));
        assert!(!ext.has("LOGIN"));
        assert_eq!(ext.size_limit(), Some(35_882_577));
        let unlimited = Extensions {
            lines: vec!["SIZE 0".into()],
        };
        assert_eq!(unlimited.size_limit(), None);
    }
}
