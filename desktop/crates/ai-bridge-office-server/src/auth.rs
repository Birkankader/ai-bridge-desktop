//! Who may open the admin pages (docs/desktop/OFFICE.md, "Admin"): the password, kept only as a
//! salted hash, the sessions a right password opens, and the brake on wrong ones.
//!
//! The password never rests anywhere as itself. On disk and in memory it is a PBKDF2-HMAC-SHA256
//! hash with its own random salt; a right password opens a session whose random token goes to the
//! browser as a cookie, and of that token too the server keeps only a hash.

use std::collections::HashMap;
use std::fmt;
use std::net::IpAddr;
use std::path::Path;
use std::sync::Mutex;

use base64::Engine as _;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// The rounds of a new hash: what OWASP asks of PBKDF2-HMAC-SHA256.
pub const ITERATIONS: u32 = 600_000;
/// The fewest and the most rounds a kept hash may name: fewer is no brake on guessing, and more
/// would let an edited file hold the server at one login.
const MIN_ITERATIONS: u32 = 1_000;
const MAX_ITERATIONS: u32 = 10_000_000;
const SALT_BYTES: usize = 16;
const HASH_BYTES: usize = 32;
/// What a kept hash starts with.
const PREFIX: &str = "$pbkdf2-sha256$";
/// The fewest characters of a new password.
pub const MIN_PASSWORD_CHARS: usize = 8;
/// The most bytes of a password that are read: more would only cost time.
pub const MAX_PASSWORD_BYTES: usize = 1024;

/// The cookie a session's token travels in.
pub const COOKIE: &str = "aib_office_admin";
/// How long a session lives after it was last used.
pub const SESSION_MS: u64 = 12 * 60 * 60 * 1000;
/// The most sessions kept; a new one past this pushes the oldest out.
const MAX_SESSIONS: usize = 32;

/// Wrong passwords from one address before it has to wait, and for how long.
pub const TRIES: u32 = 5;
pub const WAIT_MS: u64 = 10 * 60 * 1000;
/// Wrong passwords from everywhere within [`WAIT_MS`] before every login waits [`GLOBAL_WAIT_MS`]:
/// behind a proxy every address is the proxy's.
const GLOBAL_TRIES: u32 = 30;
const GLOBAL_WAIT_MS: u64 = 60 * 1000;

fn base64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD_NO_PAD
}

/// Random bytes from the operating system.
pub fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|e| format!("the system gave no random bytes: {e}"))?;
    Ok(bytes)
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// HMAC-SHA256 (RFC 2104) with a key already cut to one block.
struct Hmac {
    inner: Sha256,
    outer: Sha256,
}

impl Hmac {
    fn new(key: &[u8]) -> Hmac {
        let mut block = [0u8; 64];
        if key.len() > block.len() {
            block[..32].copy_from_slice(&Sha256::digest(key));
        } else {
            block[..key.len()].copy_from_slice(key);
        }
        let mut inner = Sha256::new();
        inner.update(block.map(|byte| byte ^ 0x36));
        let mut outer = Sha256::new();
        outer.update(block.map(|byte| byte ^ 0x5c));
        Hmac { inner, outer }
    }

    fn sign(&self, parts: &[&[u8]]) -> [u8; 32] {
        let mut inner = self.inner.clone();
        for part in parts {
            inner.update(part);
        }
        let mut outer = self.outer.clone();
        outer.update(inner.finalize());
        outer.finalize().into()
    }
}

/// PBKDF2-HMAC-SHA256 (RFC 8018), one block of output: all a 32-byte hash needs.
fn pbkdf2(password: &[u8], salt: &[u8], iterations: u32) -> [u8; HASH_BYTES] {
    let hmac = Hmac::new(password);
    let mut block = hmac.sign(&[salt, &1u32.to_be_bytes()]);
    let mut out = block;
    for _ in 1..iterations {
        block = hmac.sign(&[&block]);
        for (kept, byte) in out.iter_mut().zip(block) {
            *kept ^= byte;
        }
    }
    out
}

/// A password as it is kept: its salt, the rounds and the hash, never the password.
#[derive(Clone, PartialEq, Eq)]
pub struct PasswordHash {
    iterations: u32,
    salt: [u8; SALT_BYTES],
    hash: [u8; HASH_BYTES],
}

/// Never the salt or the hash: neither belongs in a log.
impl fmt::Debug for PasswordHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PasswordHash(pbkdf2-sha256, {} rounds)", self.iterations)
    }
}

impl PasswordHash {
    /// Hashes `password` with a new random salt and [`ITERATIONS`] rounds.
    pub fn new(password: &str) -> Result<PasswordHash, String> {
        PasswordHash::with_iterations(password, ITERATIONS)
    }

    /// As [`PasswordHash::new`] with `iterations` rounds (fewer, for tests).
    pub fn with_iterations(password: &str, iterations: u32) -> Result<PasswordHash, String> {
        let salt = random::<SALT_BYTES>()?;
        Ok(PasswordHash {
            iterations,
            salt,
            hash: pbkdf2(password.as_bytes(), &salt, iterations),
        })
    }

    /// Whether `password` is the one hashed. Takes the same time whatever is wrong with it.
    pub fn verify(&self, password: &[u8]) -> bool {
        let password = &password[..password.len().min(MAX_PASSWORD_BYTES)];
        let hash = pbkdf2(password, &self.salt, self.iterations);
        bool::from(hash.ct_eq(&self.hash))
    }

    /// The one line a file keeps: `$pbkdf2-sha256$i=<rounds>$<salt>$<hash>`, both in base64.
    pub fn encode(&self) -> String {
        format!(
            "{PREFIX}i={}${}${}",
            self.iterations,
            base64().encode(self.salt),
            base64().encode(self.hash)
        )
    }

    /// Reads a line [`PasswordHash::encode`] wrote. `None` for anything else, a password among it.
    pub fn parse(line: &str) -> Option<PasswordHash> {
        let mut parts = line.trim().strip_prefix(PREFIX)?.split('$');
        let iterations = parts.next()?.strip_prefix("i=")?.parse::<u32>().ok()?;
        let salt = base64().decode(parts.next()?).ok()?;
        let hash = base64().decode(parts.next()?).ok()?;
        if parts.next().is_some() || !(MIN_ITERATIONS..=MAX_ITERATIONS).contains(&iterations) {
            return None;
        }
        Some(PasswordHash {
            iterations,
            salt: salt.try_into().ok()?,
            hash: hash.try_into().ok()?,
        })
    }
}

/// Why a new password is not taken, in the admin page's Turkish; `None` when it is fine.
pub fn password_problem(password: &str) -> Option<&'static str> {
    if password.chars().count() < MIN_PASSWORD_CHARS {
        Some("Yeni şifre en az 8 karakter olmalı.")
    } else if password.len() > MAX_PASSWORD_BYTES {
        Some("Yeni şifre çok uzun.")
    } else if password.chars().any(char::is_control) {
        Some("Yeni şifrede satır sonu ya da denetim karakteri olamaz.")
    } else {
        None
    }
}

/// Writes `hash` as the only line of `path`, readable by its owner alone on Unix.
pub fn write_hash_file(path: &Path, hash: &PasswordHash) -> std::io::Result<()> {
    let line = format!("{}\n", hash.encode());
    crate::store::write_atomically(path, line.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// One open session.
#[derive(Debug, Clone)]
struct Session {
    /// When it ends unless used before.
    expires: u64,
    /// What every form of this session carries, so another site cannot send one for it.
    csrf: String,
}

/// The sessions right passwords opened, by the SHA-256 of their token. In memory only: a restart
/// asks everyone to log in again.
#[derive(Default)]
pub struct Sessions {
    open: Mutex<HashMap<[u8; 32], Session>>,
}

impl Sessions {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<[u8; 32], Session>> {
        self.open.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Opens a session and answers its token, for the cookie.
    pub fn open(&self, now: u64) -> Result<String, String> {
        let token = hex(&random::<32>()?);
        let csrf = hex(&random::<16>()?);
        let mut open = self.lock();
        open.retain(|_, session| session.expires > now);
        if open.len() >= MAX_SESSIONS {
            let oldest = open
                .iter()
                .min_by_key(|(_, session)| session.expires)
                .map(|(key, _)| *key);
            if let Some(oldest) = oldest {
                open.remove(&oldest);
            }
        }
        open.insert(
            Sha256::digest(token.as_bytes()).into(),
            Session {
                expires: now.saturating_add(SESSION_MS),
                csrf,
            },
        );
        Ok(token)
    }

    /// The form token of the session `token` opens, which then lives [`SESSION_MS`] from `now`.
    /// `None` for no session, or one that ended.
    pub fn check(&self, token: &str, now: u64) -> Option<String> {
        let key: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        let mut open = self.lock();
        match open.get_mut(&key) {
            Some(session) if session.expires > now => {
                session.expires = now.saturating_add(SESSION_MS);
                Some(session.csrf.clone())
            }
            Some(_) => {
                open.remove(&key);
                None
            }
            None => None,
        }
    }

    /// Ends the session of `token`.
    pub fn close(&self, token: &str) {
        let key: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        self.lock().remove(&key);
    }

    /// Ends every session: the password changed.
    pub fn close_all(&self) {
        self.lock().clear();
    }
}

/// The token in a `Cookie` header, if it has one.
pub fn cookie_token(header: &[u8]) -> Option<&str> {
    std::str::from_utf8(header)
        .ok()?
        .split(';')
        .find_map(|pair| {
            let (name, value) = pair.trim().split_once('=')?;
            (name == COOKIE && !value.is_empty()).then_some(value)
        })
}

/// The `Set-Cookie` that hands `token` to the browser: never to a script, never with a request
/// another site started.
pub fn set_cookie(token: &str) -> String {
    format!(
        "{COOKIE}={token}; Path=/; Max-Age={}; HttpOnly; SameSite=Strict",
        SESSION_MS / 1000
    )
}

/// The `Set-Cookie` that takes the cookie back.
pub fn clear_cookie() -> String {
    format!("{COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict")
}

#[derive(Debug, Clone, Copy, Default)]
struct Tries {
    count: u32,
    /// When the count began.
    since: u64,
    /// Until when this address waits.
    until: u64,
}

/// The brake on wrong passwords.
#[derive(Default)]
pub struct Throttle {
    inner: Mutex<ThrottleInner>,
}

#[derive(Default)]
struct ThrottleInner {
    by_address: HashMap<IpAddr, Tries>,
    all: Tries,
}

impl Throttle {
    fn lock(&self) -> std::sync::MutexGuard<'_, ThrottleInner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// How many milliseconds `peer` has to wait before its next try; 0 when it may try now.
    pub fn wait(&self, peer: IpAddr, now: u64) -> u64 {
        let inner = self.lock();
        let own = inner
            .by_address
            .get(&peer.to_canonical())
            .map_or(0, |tries| tries.until.saturating_sub(now));
        own.max(inner.all.until.saturating_sub(now))
    }

    /// Counts a wrong password of `peer`.
    pub fn failed(&self, peer: IpAddr, now: u64) {
        let mut inner = self.lock();
        inner
            .by_address
            .retain(|_, tries| tries.until > now || now.saturating_sub(tries.since) < WAIT_MS);
        let count = |tries: &mut Tries, most: u32, wait: u64| {
            if now.saturating_sub(tries.since) >= WAIT_MS {
                *tries = Tries {
                    count: 0,
                    since: now,
                    until: 0,
                };
            }
            tries.count += 1;
            if tries.count >= most {
                tries.until = now.saturating_add(wait);
                tries.count = 0;
                tries.since = now;
            }
        };
        count(
            inner.by_address.entry(peer.to_canonical()).or_default(),
            TRIES,
            WAIT_MS,
        );
        count(&mut inner.all, GLOBAL_TRIES, GLOBAL_WAIT_MS);
    }

    /// A right password: `peer` starts from nothing again.
    pub fn succeeded(&self, peer: IpAddr) {
        self.lock().by_address.remove(&peer.to_canonical());
    }
}

/// The fields of an `application/x-www-form-urlencoded` body or a query, in their order. Bytes that
/// are not UTF-8 after decoding become the replacement character.
pub fn form_fields(body: &[u8]) -> Vec<(String, String)> {
    body.split(|byte| *byte == b'&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let mut halves = pair.splitn(2, |byte| *byte == b'=');
            let name = decode(halves.next().unwrap_or_default());
            let value = decode(halves.next().unwrap_or_default());
            (name, value)
        })
        .collect()
}

/// The first field called `name`.
pub fn field<'a>(fields: &'a [(String, String)], name: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn decode(text: &[u8]) -> String {
    let mut out = Vec::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        match text[index] {
            b'+' => out.push(b' '),
            b'%' => {
                let pair = text
                    .get(index + 1..index + 3)
                    .and_then(|pair| std::str::from_utf8(pair).ok())
                    .and_then(|pair| u8::from_str_radix(pair, 16).ok());
                match pair {
                    Some(byte) => {
                        out.push(byte);
                        index += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            byte => out.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `text` for a query or a form value: everything but letters, digits, `-`, `.`, `_` and `~` as
/// `%XX`.
pub fn encode_component(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn hmac_matches_rfc_4231() {
        // Test case 2, and test case 6 with a key longer than a block.
        let short = Hmac::new(b"Jefe").sign(&[b"what do ya want ", b"for nothing?"]);
        assert_eq!(
            hex(&short),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        let long = Hmac::new(&[0xaa; 131])
            .sign(&[b"Test Using Larger Than Block-Size Key - Hash Key First"]);
        assert_eq!(
            hex(&long),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn pbkdf2_matches_the_known_vectors() {
        // RFC 7914, section 11, cut to the first 32 bytes, and the common "password"/"salt" ones.
        assert_eq!(
            pbkdf2(b"passwd", b"salt", 1).to_vec(),
            unhex("55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc")
        );
        assert_eq!(
            pbkdf2(b"password", b"salt", 2).to_vec(),
            unhex("ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43")
        );
        assert_eq!(
            pbkdf2(b"password", b"salt", 4096).to_vec(),
            unhex("c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a")
        );
    }

    #[test]
    fn a_hash_knows_its_password_and_no_other() {
        let hash = PasswordHash::with_iterations("çok gizli:1", 1_000).unwrap();
        assert!(hash.verify("çok gizli:1".as_bytes()));
        assert!(!hash.verify("çok gizli:2".as_bytes()));
        assert!(!hash.verify(b""));
        let again = PasswordHash::with_iterations("çok gizli:1", 1_000).unwrap();
        assert_ne!(hash.salt, again.salt, "every hash has its own salt");
        assert_ne!(hash.hash, again.hash);
    }

    #[test]
    fn the_kept_line_holds_no_password_and_reads_back() {
        let hash = PasswordHash::with_iterations("hunter2-hunter2", 1_000).unwrap();
        let line = hash.encode();
        assert!(line.starts_with("$pbkdf2-sha256$i=1000$"), "{line}");
        assert!(!line.contains("hunter2"));
        assert_eq!(
            PasswordHash::parse(&format!("{line}\r\n")),
            Some(hash.clone())
        );
        assert!(!format!("{hash:?}").contains(&base64().encode(hash.hash)));
        for other in [
            "hunter2-hunter2",
            "",
            "$pbkdf2-sha256$i=5$AAAA$AAAA",
            "$pbkdf2-sha256$i=1000$AAAA$AAAA",
            &format!("{line}$more"),
            &line.replace("i=1000", "i=99999999"),
        ] {
            assert_eq!(PasswordHash::parse(other), None, "{other}");
        }
    }

    #[test]
    fn a_hash_file_holds_one_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("admin-password");
        let hash = PasswordHash::with_iterations("a long password", 1_000).unwrap();
        write_hash_file(&path, &hash).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, format!("{}\n", hash.encode()));
        assert_eq!(PasswordHash::parse(&text), Some(hash));
    }

    #[test]
    fn new_passwords_have_a_least_length() {
        assert!(password_problem("kısa").is_some());
        assert!(password_problem("sekizkar").is_none());
        assert!(password_problem("with\nnewline").is_some());
        assert!(password_problem(&"x".repeat(MAX_PASSWORD_BYTES + 1)).is_some());
    }

    #[test]
    fn a_session_lives_while_used_and_ends() {
        let sessions = Sessions::default();
        let token = sessions.open(1_000).unwrap();
        assert_eq!(token.len(), 64);
        let csrf = sessions.check(&token, 2_000).unwrap();
        assert_eq!(csrf.len(), 32);
        assert_eq!(sessions.check("not a token", 2_000), None);
        // Used again within its life, it lives on from then.
        let late = 2_000 + SESSION_MS - 1;
        assert_eq!(sessions.check(&token, late), Some(csrf.clone()));
        assert_eq!(sessions.check(&token, late + SESSION_MS - 1), Some(csrf));
        assert_eq!(sessions.check(&token, late + 3 * SESSION_MS), None);
        let other = sessions.open(5).unwrap();
        sessions.close(&other);
        assert_eq!(sessions.check(&other, 6), None);
        let third = sessions.open(5).unwrap();
        sessions.close_all();
        assert_eq!(sessions.check(&third, 6), None);
    }

    #[test]
    fn only_so_many_sessions_are_kept() {
        let sessions = Sessions::default();
        let first = sessions.open(1).unwrap();
        for at in 2..=(MAX_SESSIONS as u64 + 1) {
            sessions.open(at).unwrap();
        }
        assert_eq!(
            sessions.check(&first, 100),
            None,
            "the oldest was pushed out"
        );
        assert_eq!(sessions.lock().len(), MAX_SESSIONS);
    }

    #[test]
    fn the_cookie_is_found_among_others() {
        assert_eq!(
            cookie_token(b"theme=dark; aib_office_admin=abc123; other=1"),
            Some("abc123")
        );
        assert_eq!(cookie_token(b"aib_office_admin="), None);
        assert_eq!(cookie_token(b"xaib_office_admin=abc"), None);
        let set = set_cookie("abc");
        assert!(set.contains("HttpOnly") && set.contains("SameSite=Strict"));
        assert!(clear_cookie().contains("Max-Age=0"));
    }

    #[test]
    fn wrong_passwords_make_an_address_wait() {
        let throttle = Throttle::default();
        let peer = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 7));
        let other = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 8));
        for _ in 0..TRIES - 1 {
            throttle.failed(peer, 1_000);
            assert_eq!(throttle.wait(peer, 1_000), 0);
        }
        throttle.failed(peer, 1_000);
        assert_eq!(throttle.wait(peer, 1_000), WAIT_MS);
        assert_eq!(throttle.wait(other, 1_000), 0, "another address may try");
        assert_eq!(throttle.wait(peer, 1_000 + WAIT_MS), 0);
        // The same address as IPv4 in IPv6 is the same address.
        let mapped: IpAddr = "::ffff:10.0.0.7".parse().unwrap();
        assert_eq!(throttle.wait(mapped, 1_000), WAIT_MS);
        // Tries spread over more than the window never add up.
        let slow = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 9));
        for round in 0..20 {
            throttle.failed(slow, 5_000 + round * WAIT_MS);
        }
        assert_eq!(throttle.wait(slow, 5_000 + 20 * WAIT_MS), 0);
        throttle.failed(other, 9_000);
        throttle.succeeded(other);
        assert!(!throttle.lock().by_address.contains_key(&other));
    }

    #[test]
    fn many_wrong_passwords_from_everywhere_make_everyone_wait() {
        let throttle = Throttle::default();
        for n in 0..GLOBAL_TRIES {
            let peer = IpAddr::V4(Ipv4Addr::new(10, 0, 1, u8::try_from(n).unwrap()));
            throttle.failed(peer, 1_000);
        }
        let fresh = IpAddr::V4(Ipv4Addr::new(10, 0, 2, 1));
        assert_eq!(throttle.wait(fresh, 1_000), GLOBAL_WAIT_MS);
        assert_eq!(throttle.wait(fresh, 1_000 + GLOBAL_WAIT_MS), 0);
    }

    #[test]
    fn form_fields_are_decoded() {
        let fields = form_fields(b"id=a%40b&note=iki+kelime+%C3%A7ay&empty=&bad=%zz&flag");
        assert_eq!(field(&fields, "id"), Some("a@b"));
        assert_eq!(field(&fields, "note"), Some("iki kelime çay"));
        assert_eq!(field(&fields, "empty"), Some(""));
        assert_eq!(field(&fields, "bad"), Some("%zz"));
        assert_eq!(field(&fields, "flag"), Some(""));
        assert_eq!(field(&fields, "none"), None);
        assert_eq!(encode_component("a@b c/ç"), "a%40b%20c%2F%C3%A7");
        let round = form_fields(format!("x={}", encode_component("a@b c/ç&=+")).as_bytes());
        assert_eq!(field(&round, "x"), Some("a@b c/ç&=+"));
    }
}
