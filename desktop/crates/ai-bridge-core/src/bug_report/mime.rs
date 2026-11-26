//! The RFC 5322 message of a bug report: headers, a UTF-8 text part and attachments, all of it in
//! seven-bit ASCII so any mail server carries it (base64 bodies, RFC 2047 subject, RFC 2231 file
//! names). Header values never carry a line break: one is turned into a space, so text typed in
//! the form cannot add a header.

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;

/// One attached file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// What the message says and who it is from and to.
#[derive(Debug, Clone)]
pub struct Message<'a> {
    pub from: &'a str,
    pub to: &'a [String],
    pub subject: &'a str,
    pub text: &'a str,
    pub attachments: &'a [Attachment],
    /// The `Date` header, already formatted (RFC 5322).
    pub date: &'a str,
    /// A unique id, for the `Message-ID` and the MIME boundary.
    pub id: &'a str,
    /// The `X-Mailer` header.
    pub mailer: &'a str,
}

/// Base64 in lines of 76 characters, each ended with CRLF.
fn base64_lines(bytes: &[u8]) -> String {
    let encoded = STANDARD.encode(bytes);
    let mut out = String::with_capacity(encoded.len() + encoded.len() / 76 * 2 + 2);
    for chunk in encoded.as_bytes().chunks(76) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or_default());
        out.push_str("\r\n");
    }
    out
}

/// A header value on one line: control characters (a CR or LF among them) become spaces.
fn one_line(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// RFC 2047 encoded words for a header value that is not plain ASCII, each at most 75 characters
/// and folded onto lines of their own; a plain ASCII value as it is.
pub fn encoded_words(value: &str) -> String {
    let value = one_line(value);
    if value
        .bytes()
        .all(|b| (0x20..0x7f).contains(&b) && b != b'=' && b != b'?')
    {
        return value;
    }
    // 45 bytes are 60 base64 characters: with `=?UTF-8?B?` and `?=` a word of 72.
    let mut words = Vec::new();
    let mut chunk = String::new();
    for c in value.chars() {
        if chunk.len() + c.len_utf8() > 45 {
            words.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(chunk.as_bytes())));
            chunk.clear();
        }
        chunk.push(c);
    }
    if !chunk.is_empty() {
        words.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(chunk.as_bytes())));
    }
    words.join("\r\n ")
}

/// A file name for `filename="..."`: ASCII letters, digits and `._- ` kept, anything else `_`.
fn ascii_file_name(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe = safe.trim();
    if safe.is_empty() {
        "attachment".to_owned()
    } else {
        safe.to_owned()
    }
}

/// RFC 2231's `filename*=UTF-8''...` for a name that is not plain ASCII.
fn extended_file_name(name: &str) -> Option<String> {
    if name.is_ascii() {
        return None;
    }
    let mut encoded = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    Some(format!("UTF-8''{encoded}"))
}

/// A MIME type as given when it looks like one, else `application/octet-stream`.
fn content_type(value: &str) -> &str {
    let valid = value.split_once('/').is_some_and(|(kind, sub)| {
        let token = |part: &str| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-' | b'_'))
        };
        token(kind) && token(sub)
    });
    if valid {
        value
    } else {
        "application/octet-stream"
    }
}

/// The whole message, CRLF line ends.
pub fn build(message: &Message<'_>) -> Vec<u8> {
    let boundary = format!("=_aibridge_{}", one_line(message.id));
    let mut out = String::new();
    let header = |out: &mut String, name: &str, value: &str| {
        out.push_str(name);
        out.push_str(": ");
        out.push_str(value);
        out.push_str("\r\n");
    };
    header(&mut out, "From", &one_line(message.from));
    header(
        &mut out,
        "To",
        &message
            .to
            .iter()
            .map(|to| one_line(to))
            .collect::<Vec<_>>()
            .join(", "),
    );
    header(&mut out, "Reply-To", &one_line(message.from));
    header(&mut out, "Subject", &encoded_words(message.subject));
    header(&mut out, "Date", &one_line(message.date));
    header(
        &mut out,
        "Message-ID",
        &format!("<{}@ai-bridge.local>", one_line(message.id)),
    );
    header(&mut out, "MIME-Version", "1.0");
    header(&mut out, "X-Mailer", &encoded_words(message.mailer));
    header(
        &mut out,
        "Content-Type",
        &format!("multipart/mixed; boundary=\"{boundary}\""),
    );
    out.push_str("\r\n");
    out.push_str("This is a multi-part message in MIME format.\r\n");

    out.push_str(&format!("\r\n--{boundary}\r\n"));
    header(&mut out, "Content-Type", "text/plain; charset=UTF-8");
    header(&mut out, "Content-Transfer-Encoding", "base64");
    out.push_str("\r\n");
    out.push_str(&base64_lines(
        message
            .text
            .replace("\r\n", "\n")
            .replace('\n', "\r\n")
            .as_bytes(),
    ));

    for attachment in message.attachments {
        let ascii = ascii_file_name(&attachment.name);
        let extended = extended_file_name(&attachment.name);
        out.push_str(&format!("\r\n--{boundary}\r\n"));
        header(
            &mut out,
            "Content-Type",
            &format!(
                "{}; name=\"{ascii}\"",
                content_type(&attachment.content_type)
            ),
        );
        let disposition = match extended {
            Some(extended) => {
                format!("attachment; filename=\"{ascii}\";\r\n filename*={extended}")
            }
            None => format!("attachment; filename=\"{ascii}\""),
        };
        header(&mut out, "Content-Disposition", &disposition);
        header(&mut out, "Content-Transfer-Encoding", "base64");
        out.push_str("\r\n");
        out.push_str(&base64_lines(&attachment.bytes));
    }
    out.push_str(&format!("\r\n--{boundary}--\r\n"));
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample<'a>(to: &'a [String], attachments: &'a [Attachment]) -> Message<'a> {
        Message {
            from: "ada@example.com",
            to,
            subject: "[AI Bridge] Kaydet düğmesi çalışmıyor",
            text: "Satır 1\nSatır 2",
            attachments,
            date: "Thu, 26 Nov 2026 10:00:00 +0000",
            id: "1234",
            mailer: "AI Bridge 0.52.0",
        }
    }

    /// The decoded body of the first base64 part.
    fn first_body(message: &str) -> String {
        let marker = "Content-Transfer-Encoding: base64\r\n\r\n";
        let start = message.find(marker).unwrap() + marker.len();
        let end = start + message[start..].find("\r\n\r\n--").unwrap();
        let body: String = message[start..end].split("\r\n").collect();
        String::from_utf8(STANDARD.decode(body).unwrap()).unwrap()
    }

    #[test]
    fn the_message_is_ascii_with_crlf_lines_and_the_text_decodes() {
        let to = vec!["dev@example.com".to_owned()];
        let attachments = vec![Attachment {
            name: "ekran görüntüsü.png".to_owned(),
            content_type: "image/png".to_owned(),
            bytes: vec![0x89, b'P', b'N', b'G'],
        }];
        let bytes = build(&sample(&to, &attachments));
        assert!(bytes.is_ascii());
        let text = String::from_utf8(bytes).unwrap();
        // Every line ends in CRLF, and none is longer than SMTP allows.
        assert!(!text.replace("\r\n", "").contains('\n'));
        assert!(text.split("\r\n").all(|line| line.len() <= 998));
        assert!(text.contains("To: dev@example.com\r\n"));
        assert!(text.contains("Reply-To: ada@example.com\r\n"));
        assert!(text.contains("Subject: =?UTF-8?B?"));
        assert!(text.contains("filename=\"ekran g_r_nt_s_.png\";\r\n filename*=UTF-8''ekran%20g%C3%B6r%C3%BCnt%C3%BCs%C3%BC.png"));
        assert!(text.ends_with("--=_aibridge_1234--\r\n"));
        assert_eq!(first_body(&text), "Satır 1\r\nSatır 2");
    }

    #[test]
    fn a_line_break_in_a_header_value_adds_no_header() {
        let to = vec!["dev@example.com\r\nBcc: x@example.com".to_owned()];
        let text = String::from_utf8(build(&sample(&to, &[]))).unwrap();
        assert!(!text.contains("\r\nBcc:"));
        assert!(text.contains("To: dev@example.com  Bcc: x@example.com\r\n"));
    }

    #[test]
    fn a_long_subject_is_folded_into_words_that_decode_back() {
        let subject = "ğ".repeat(100);
        let encoded = encoded_words(&subject);
        let mut decoded = Vec::new();
        for word in encoded.split("\r\n ") {
            assert!(word.len() <= 75, "{word}");
            let inner = word
                .strip_prefix("=?UTF-8?B?")
                .unwrap()
                .strip_suffix("?=")
                .unwrap();
            decoded.extend(STANDARD.decode(inner).unwrap());
        }
        assert_eq!(String::from_utf8(decoded).unwrap(), subject);
        assert_eq!(encoded_words("Plain subject"), "Plain subject");
        // `=?` in a plain value would read as an encoded word.
        assert!(encoded_words("a =?b?= c").starts_with("=?UTF-8?B?"));
    }

    #[test]
    fn an_unknown_content_type_is_octet_stream() {
        assert_eq!(content_type("image/png"), "image/png");
        assert_eq!(
            content_type("text/plain; charset=x"),
            "application/octet-stream"
        );
        assert_eq!(content_type(""), "application/octet-stream");
        assert_eq!(ascii_file_name("..\\..//"), ".._..__");
        assert_eq!(ascii_file_name("ğ"), "_");
        assert_eq!(ascii_file_name(""), "attachment");
    }
}
