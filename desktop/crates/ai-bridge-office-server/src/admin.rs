//! The admin page (`GET /`, `GET /admin.json`): who may open it, and the page itself.
//!
//! This is the one place names leave the server next to token counts, so it is closed by default:
//! without a password only the server machine itself may open it, and with one every request must
//! carry it, from this machine too (a reverse proxy on the machine makes every peer look local).

use std::fmt::Write as _;
use std::net::IpAddr;

use base64::Engine as _;
use jiff::tz::TimeZone;
use jiff::Timestamp;
use subtle::ConstantTimeEq;

use crate::state::{AdminView, Ranked, RoomState};

/// The realm of the Basic auth challenge.
pub const REALM: &str = "AI Bridge office";

/// Whether a request may see the admin page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow,
    /// 401 with a Basic challenge: a password is set and the request did not carry it.
    Unauthorized,
    /// 403: no password is set and the request is not from this machine.
    Forbidden,
}

/// Decides from the configured password, the peer's address and the `Authorization` header.
pub fn decide(password: Option<&str>, peer: IpAddr, authorization: Option<&[u8]>) -> Decision {
    match password {
        None if peer.to_canonical().is_loopback() => Decision::Allow,
        None => Decision::Forbidden,
        Some(expected) => {
            let given = authorization.and_then(basic_password);
            let matches = given.is_some_and(|given| bool::from(given.ct_eq(expected.as_bytes())));
            if matches {
                Decision::Allow
            } else {
                Decision::Unauthorized
            }
        }
    }
}

/// The password of a `Basic` header (any user name), as bytes.
fn basic_password(header: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(header).ok()?.trim();
    let (scheme, credentials) = text.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(credentials.trim())
        .ok()?;
    let colon = decoded.iter().position(|byte| *byte == b':')?;
    Some(decoded[colon + 1..].to_vec())
}

/// Escapes text for HTML element content and quoted attributes. Every string a client sent (names,
/// ids, app versions) goes through here before it is put in the page.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// A count with dots between thousands, the Turkish way: 1.234.567.
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push('.');
        }
        out.push(digit);
    }
    out
}

/// How long ago `then` was, in short Turkish words.
fn ago(now: u64, then: u64) -> String {
    let seconds = now.saturating_sub(then) / 1000;
    match seconds {
        0..=59 => "az önce".to_string(),
        60..=3_599 => format!("{} dk önce", seconds / 60),
        3_600..=86_399 => format!("{} sa önce", seconds / 3_600),
        _ => format!("{} gün önce", seconds / 86_400),
    }
}

/// A moment on the server's clock, `08.12.2026 14:05`.
fn clock(ms: u64, tz: &TimeZone) -> String {
    i64::try_from(ms)
        .ok()
        .and_then(|ms| Timestamp::from_millisecond(ms).ok())
        .map(|ts| {
            ts.to_zoned(tz.clone())
                .strftime("%d.%m.%Y %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

/// A day `YYYY-MM-DD` as `07.12.2026`.
fn day(key: &str) -> String {
    match (key.get(0..4), key.get(5..7), key.get(8..10)) {
        (Some(y), Some(m), Some(d)) => format!("{d}.{m}.{y}"),
        _ => escape(key),
    }
}

fn state_label(state: RoomState) -> (&'static str, &'static str) {
    match state {
        RoomState::Working => ("working", "Çalışıyor"),
        RoomState::Idle => ("idle", "Boşta"),
        RoomState::Offline => ("offline", "Uyuyor"),
    }
}

const STYLE: &str = r#"
:root { --bg:#f7f1e8; --card:#fffdf9; --ink:#3b2f27; --soft:#8a7a6d; --line:#eadfce;
  --accent:#c4683f; --work:#2f8a5c; --work-bg:#e2f3e9; --idle:#a46a12; --idle-bg:#fbeed3;
  --off:#6c6f82; --off-bg:#ecedf3; }
* { box-sizing:border-box; }
body { margin:0; background:var(--bg); color:var(--ink);
  font:15px/1.5 "Segoe UI", system-ui, -apple-system, "Helvetica Neue", Arial, sans-serif; }
main { max-width:1100px; margin:0 auto; padding:32px 20px 48px; }
header { display:flex; align-items:baseline; justify-content:space-between; flex-wrap:wrap; gap:8px;
  margin-bottom:24px; }
h1 { margin:0; font-size:28px; letter-spacing:-0.01em; }
h1 span { color:var(--accent); }
.meta { color:var(--soft); font-size:13px; }
h2 { margin:0 0 12px; font-size:17px; }
h2 small { color:var(--soft); font-weight:normal; font-size:13px; margin-left:6px; }
.card { background:var(--card); border:1px solid var(--line); border-radius:16px; padding:18px 20px;
  box-shadow:0 6px 18px rgba(120,80,40,0.06); }
.room { margin-bottom:24px; }
.boards { display:grid; grid-template-columns:1fr; gap:16px; }
@media (min-width:640px) { .boards { grid-template-columns:repeat(2, 1fr); } }
@media (min-width:1080px) { .boards { grid-template-columns:repeat(4, 1fr); } }
table { width:100%; border-collapse:collapse; }
th { text-align:left; font-size:12px; font-weight:600; color:var(--soft); text-transform:uppercase;
  letter-spacing:0.04em; padding:6px 8px; border-bottom:1px solid var(--line); }
td { padding:8px; border-bottom:1px solid var(--line); vertical-align:middle; }
tr:last-child td { border-bottom:none; }
td.num, th.num { text-align:right; font-variant-numeric:tabular-nums; white-space:nowrap; }
td.rank { width:2.5em; color:var(--soft); font-variant-numeric:tabular-nums; }
.id { color:var(--soft); font-size:12px; margin-left:6px; }
.pill { display:inline-flex; align-items:center; gap:6px; padding:2px 10px; border-radius:999px;
  font-size:13px; font-weight:600; }
.pill::before { content:""; width:7px; height:7px; border-radius:50%; background:currentColor; }
.working { color:var(--work); background:var(--work-bg); }
.idle { color:var(--idle); background:var(--idle-bg); }
.offline { color:var(--off); background:var(--off-bg); }
.away td { opacity:0.55; }
.empty { color:var(--soft); font-style:italic; padding:8px 0; }
.first td { font-weight:600; }
"#;

/// The admin page. `tz` is the zone times are shown in (the server's own).
pub fn render(view: &AdminView, tz: &TimeZone) -> String {
    let mut page = String::with_capacity(8 * 1024);
    page.push_str("<!DOCTYPE html>\n<html lang=\"tr\">\n<head>\n<meta charset=\"utf-8\">\n");
    page.push_str("<meta http-equiv=\"refresh\" content=\"30\">\n");
    page.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    page.push_str("<title>AI Bridge Ofis</title>\n<style>");
    page.push_str(STYLE);
    page.push_str("</style>\n</head>\n<body>\n<main>\n<header>\n");
    page.push_str("<h1>AI Bridge <span>Ofis</span></h1>\n");
    let _ = writeln!(
        page,
        "<div class=\"meta\">Güncellendi: {} · sayfa 30 saniyede bir yenilenir</div>",
        clock(view.now, tz)
    );
    page.push_str("</header>\n");

    page.push_str("<section class=\"card room\">\n");
    let online = view
        .people
        .iter()
        .filter(|p| p.state != RoomState::Offline)
        .count();
    let _ = writeln!(
        page,
        "<h2>Oda<small>{} kişi, {} masada</small></h2>",
        view.people.len(),
        online
    );
    if view.people.is_empty() {
        page.push_str("<div class=\"empty\">Henüz kimse gelmedi.</div>\n");
    } else {
        page.push_str("<table>\n<tr><th>Ad</th><th>Durum</th><th>Ne zamandan beri</th>");
        page.push_str("<th>Son görülme</th><th>Uygulama</th><th class=\"num\">Bugün</th>");
        page.push_str("<th class=\"num\">Harcanabilir</th><th class=\"num\">Eşya</th></tr>\n");
        for person in &view.people {
            let (class, label) = state_label(person.state);
            let mut apps: Vec<&str> = person
                .installs
                .iter()
                .filter_map(|install| install.app.as_deref())
                .collect();
            apps.sort_unstable();
            apps.dedup();
            let _ = writeln!(
                page,
                "<tr{}><td>{}<span class=\"id\">{}</span></td><td><span class=\"pill {class}\">{label}</span></td>\
                 <td title=\"{}\">{}</td><td title=\"{}\">{}</td><td>{}</td><td class=\"num\">{}</td>\
                 <td class=\"num\" title=\"{} harcandı\">{}</td><td class=\"num\">{}</td></tr>",
                if person.listed { "" } else { " class=\"away\"" },
                escape(&person.name),
                escape(&person.id),
                clock(person.since, tz),
                ago(view.now, person.since),
                clock(person.last_seen, tz),
                ago(view.now, person.last_seen),
                escape(&apps.join(", ")),
                thousands(person.today_usage.tokens()),
                thousands(person.spent),
                thousands(person.balance),
                person.owned,
            );
        }
        page.push_str("</table>\n");
    }
    page.push_str("</section>\n");

    page.push_str("<section class=\"boards\">\n");
    board(
        &mut page,
        "Bugün (şimdiye kadar)",
        &day(&view.today),
        Some(view.today_ranking.as_slice()),
    );
    match &view.leaderboard {
        Some(snapshot) => {
            let periods = &snapshot.periods;
            let as_of = day(&snapshot.as_of);
            board(&mut page, "Dün", &as_of, Some(periods.day.as_slice()));
            board(
                &mut page,
                "Son 7 gün",
                &format!("{as_of} dahil"),
                Some(periods.week.as_slice()),
            );
            board(
                &mut page,
                "Son 30 gün",
                &format!("{as_of} dahil"),
                Some(periods.month.as_slice()),
            );
        }
        None => {
            for title in ["Dün", "Son 7 gün", "Son 30 gün"] {
                board(&mut page, title, "", None);
            }
        }
    }
    page.push_str("</section>\n</main>\n</body>\n</html>\n");
    page
}

fn board(page: &mut String, title: &str, note: &str, rows: Option<&[Ranked]>) {
    page.push_str("<div class=\"card\">\n");
    let _ = writeln!(page, "<h2>{title}<small>{note}</small></h2>");
    match rows {
        None => page.push_str("<div class=\"empty\">Tablo henüz hazırlanmadı.</div>\n"),
        Some([]) => page.push_str("<div class=\"empty\">Henüz kimse token harcamadı.</div>\n"),
        Some(rows) => {
            page.push_str("<table>\n");
            for row in rows {
                let _ =
                    writeln!(
                    page,
                    "<tr{}><td class=\"rank\">{}.</td><td>{}</td><td class=\"num\">{}</td></tr>",
                    if row.rank == 1 { " class=\"first\"" } else { "" },
                    row.rank,
                    escape(&row.name),
                    thousands(row.tokens),
                );
            }
            page.push_str("</table>\n");
        }
    }
    page.push_str("</div>\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::parse_presence;
    use crate::state::State;
    use std::net::{Ipv4Addr, Ipv6Addr};

    const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
    const REMOTE: IpAddr = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 7));

    fn basic(user: &str, password: &str) -> Vec<u8> {
        let encoded =
            base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"));
        format!("Basic {encoded}").into_bytes()
    }

    #[test]
    fn without_a_password_only_this_machine_may_look() {
        assert_eq!(decide(None, LOOPBACK, None), Decision::Allow);
        assert_eq!(
            decide(None, IpAddr::V6(Ipv6Addr::LOCALHOST), None),
            Decision::Allow
        );
        let mapped: IpAddr = "::ffff:127.0.0.1".parse().unwrap();
        assert_eq!(decide(None, mapped, None), Decision::Allow);
        assert_eq!(decide(None, REMOTE, None), Decision::Forbidden);
        let header = basic("admin", "anything");
        assert_eq!(decide(None, REMOTE, Some(&header)), Decision::Forbidden);
    }

    #[test]
    fn with_a_password_every_request_must_carry_it() {
        let password = Some("çok gizli:1");
        assert_eq!(decide(password, LOOPBACK, None), Decision::Unauthorized);
        assert_eq!(decide(password, REMOTE, None), Decision::Unauthorized);
        let wrong = basic("admin", "çok gizli:2");
        assert_eq!(
            decide(password, REMOTE, Some(&wrong)),
            Decision::Unauthorized
        );
        let right = basic("any user", "çok gizli:1");
        assert_eq!(decide(password, REMOTE, Some(&right)), Decision::Allow);
        assert_eq!(decide(password, LOOPBACK, Some(&right)), Decision::Allow);
        let lower_scheme = String::from_utf8(right.clone())
            .unwrap()
            .replacen("Basic", "basic", 1);
        assert_eq!(
            decide(password, REMOTE, Some(lower_scheme.as_bytes())),
            Decision::Allow
        );
        for broken in [
            b"Bearer x".to_vec(),
            b"Basic !!!".to_vec(),
            b"Basic".to_vec(),
            basic("", "").split_at(6).1.to_vec(),
        ] {
            assert_eq!(
                decide(password, REMOTE, Some(&broken)),
                Decision::Unauthorized
            );
        }
    }

    #[test]
    fn escape_neutralizes_markup() {
        assert_eq!(
            escape("<script>alert(1)</script> & \"x\" 'y'"),
            "&lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;x&quot; &#39;y&#39;"
        );
    }

    #[test]
    fn thousands_are_grouped_with_dots() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_000), "1.000");
        assert_eq!(thousands(1_234_567), "1.234.567");
        assert_eq!(thousands(12_345_678_901), "12.345.678.901");
    }

    #[test]
    fn the_page_shows_names_escaped_and_numbers_grouped() {
        let today = jiff::civil::Date::new(2026, 12, 8).unwrap();
        let now = 1_765_190_000_000;
        let mut state = State::default();
        let body = serde_json::json!({
            "protocol": 1, "user": "evil", "name": "<script>alert(1)</script>",
            "install": "i", "state": "working", "app": "<b>1</b>",
            "usage": {
                "2026-12-07": { "input": 1_234_000, "output": 567 },
                "2026-12-08": { "input": 5_000, "output": 0 }
            }
        });
        let presence = parse_presence(body.to_string().as_bytes()).unwrap();
        state.presence(&presence, now, today);
        state.ensure_snapshot(today, now);
        let page = render(&state.admin_view(now, today), &TimeZone::UTC);
        assert!(!page.contains("<script>"), "{page}");
        assert!(!page.contains("<b>1</b>"));
        assert!(page.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(page.contains("1.234.567"));
        assert!(page.contains("5.000"));
        assert!(page.contains("<title>AI Bridge Ofis</title>"));
        assert!(page.contains("Çalışıyor"));
        for heading in ["Bugün (şimdiye kadar)", "Dün", "Son 7 gün", "Son 30 gün"] {
            assert!(page.contains(heading), "{heading} missing");
        }
        assert!(page.contains("http-equiv=\"refresh\" content=\"30\""));
        assert!(page.contains("Harcanabilir"));
        // Every token of the two days is in the wallet, none spent.
        assert!(page.contains("title=\"0 harcandı\">1.239.567<"), "{page}");
    }

    #[test]
    fn the_page_without_people_or_snapshot() {
        let today = jiff::civil::Date::new(2026, 12, 8).unwrap();
        let page = render(&State::default().admin_view(5, today), &TimeZone::UTC);
        assert!(page.contains("Henüz kimse gelmedi."));
        assert!(page.contains("Tablo henüz hazırlanmadı."));
    }
}
