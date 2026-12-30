//! The admin pages: the office with names (`GET /`), one person and everything the admin can do to
//! them (`GET /admin/person`), the songs of the music box (`GET /admin/music`), the campaigns of the
//! shop (`GET /admin/campaigns`), the rules and the password (`GET /admin/settings`) and the login.
//!
//! This is the one place names leave the server next to token counts, and the one place anything in
//! the office can be changed by hand, so it is closed by default: without a password only the server
//! machine itself may open it, and with one every request must come from a session a right password
//! opened, from this machine too (a reverse proxy on the machine makes every peer look local).
//! Who is let in is decided in `server.rs`; this file only draws.
//!
//! The pages are plain HTML and forms, no script: the content policy allows none, so a name someone
//! sent can never run as one. Every string that came from a client goes through [`escape`].

use std::fmt::Write as _;

use jiff::tz::TimeZone;
use jiff::Timestamp;

use crate::auth::encode_component;
use crate::board::{self, NoteAdmin};
use crate::campaigns::{
    may_be_given, summary, thing_name, Campaign, Group, Offer, Status, When, COIN, MAX_CAMPAIGNS,
    MAX_CAMPAIGN_NAME, MAX_FREEBIES, MAX_PERCENT,
};
use crate::catalog::{Area, Catalog, Season};
use crate::moderation::{AdminDetail, Flag, LogEntry, Rules};
use crate::music::Song;
use crate::organization::{self, Organization};
use crate::scene::{day_name, Scene, ThemeChoice, MAX_TALK_MINUTES};
use crate::songs::{length_text, MAX_SONGS, MAX_SONG_TEXT};
use crate::state::{AdminPerson, AdminView, Ranked, RoomState, State};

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
    if then == 0 {
        return "—".to_string();
    }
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
    if ms == 0 {
        return String::new();
    }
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

/// How many whole hours the server's clock is ahead of UTC at `ms`.
fn hours_ahead(ms: u64, tz: &TimeZone) -> i32 {
    i64::try_from(ms)
        .ok()
        .and_then(|ms| Timestamp::from_millisecond(ms).ok())
        .map_or(0, |ts| tz.to_offset(ts).seconds().div_euclid(3600))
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
  --off:#6c6f82; --off-bg:#ecedf3; --bad:#b3372f; --bad-bg:#fbe4e1; --gold:#9a6b00; --gold-bg:#fbefc9; }
* { box-sizing:border-box; }
body { margin:0; background:var(--bg); color:var(--ink);
  font:15px/1.5 "Segoe UI", system-ui, -apple-system, "Helvetica Neue", Arial, sans-serif; }
main { max-width:1100px; margin:0 auto; padding:32px 20px 48px; }
header { display:flex; align-items:baseline; justify-content:space-between; flex-wrap:wrap; gap:8px;
  margin-bottom:24px; }
h1 { margin:0; font-size:28px; letter-spacing:-0.01em; }
h1 span { color:var(--accent); }
h1 a { color:inherit; text-decoration:none; }
a { color:var(--accent); }
.meta { color:var(--soft); font-size:13px; }
nav { display:flex; gap:14px; align-items:center; font-size:14px; }
nav form { display:inline; }
.side label { display:inline-block; margin-right:12px; }
h2 { margin:0 0 12px; font-size:17px; }
h2 small { color:var(--soft); font-weight:normal; font-size:13px; margin-left:6px; }
h3 { margin:18px 0 8px; font-size:14px; color:var(--soft); text-transform:uppercase; letter-spacing:0.04em; }
.card { background:var(--card); border:1px solid var(--line); border-radius:16px; padding:18px 20px;
  box-shadow:0 6px 18px rgba(120,80,40,0.06); margin-bottom:16px; }
.room { margin-bottom:24px; overflow-x:auto; }
.boards { display:grid; grid-template-columns:1fr; gap:16px; }
.boards .card { margin-bottom:0; }
@media (min-width:640px) { .boards { grid-template-columns:repeat(2, 1fr); } }
@media (min-width:1080px) { .boards { grid-template-columns:repeat(4, 1fr); } }
.cols { display:grid; grid-template-columns:1fr; gap:16px; }
@media (min-width:860px) { .cols { grid-template-columns:repeat(2, 1fr); } }
.cols .card { margin-bottom:0; }
table { width:100%; border-collapse:collapse; }
th { text-align:left; font-size:12px; font-weight:600; color:var(--soft); text-transform:uppercase;
  letter-spacing:0.04em; padding:6px 8px; border-bottom:1px solid var(--line); }
td { padding:8px; border-bottom:1px solid var(--line); vertical-align:middle; }
tr:last-child td { border-bottom:none; }
td.num, th.num { text-align:right; font-variant-numeric:tabular-nums; white-space:nowrap; }
td.rank { width:2.5em; color:var(--soft); font-variant-numeric:tabular-nums; }
.id { color:var(--soft); font-size:12px; margin-left:6px; }
.pill { display:inline-flex; align-items:center; gap:6px; padding:2px 10px; border-radius:999px;
  font-size:13px; font-weight:600; white-space:nowrap; }
.pill::before { content:""; width:7px; height:7px; border-radius:50%; background:currentColor; }
.tag { display:inline-block; padding:1px 8px; border-radius:999px; font-size:12px; font-weight:600;
  margin-left:6px; white-space:nowrap; }
.tag.flag { color:var(--idle); background:var(--idle-bg); }
.tag.bad { color:var(--bad); background:var(--bad-bg); }
.tag.gold { color:var(--gold); background:var(--gold-bg); }
.tag.grey { color:var(--off); background:var(--off-bg); }
.working { color:var(--work); background:var(--work-bg); }
.idle { color:var(--idle); background:var(--idle-bg); }
.offline { color:var(--off); background:var(--off-bg); }
.away td { opacity:0.55; }
.struck td { color:var(--soft); text-decoration:line-through; }
.struck td.act { text-decoration:none; }
.less { color:var(--bad); font-weight:600; }
.empty { color:var(--soft); font-style:italic; padding:8px 0; }
.first td { font-weight:600; }
.notice { padding:10px 14px; border-radius:12px; margin-bottom:16px; font-weight:600; }
.notice.ok { color:var(--work); background:var(--work-bg); }
.notice.err { color:var(--bad); background:var(--bad-bg); }
.hint { color:var(--soft); font-size:13px; margin:6px 0 0; }
form.row { display:flex; flex-wrap:wrap; gap:8px; align-items:center; margin:8px 0; }
form.inline { display:inline; }
label { font-size:13px; color:var(--soft); }
input[type=text], input[type=password], input[type=number], input[type=date], select, textarea { font:inherit; color:inherit; background:#fff;
  border:1px solid var(--line); border-radius:10px; padding:6px 10px; min-width:0; }
textarea { width:100%; min-height:64px; resize:vertical; }
button { font:inherit; font-weight:600; color:#fff; background:var(--accent); border:none;
  border-radius:10px; padding:6px 14px; cursor:pointer; }
button.quiet { color:var(--ink); background:#f1e8da; }
button.danger { background:var(--bad); }
button.small { padding:2px 10px; font-size:13px; }
button.link { background:none; color:var(--accent); padding:0; font-weight:normal; text-decoration:underline; }
.strip { display:inline-grid; grid-template-columns:repeat(24, 7px); gap:1px; vertical-align:middle; }
.strip i { height:14px; border-radius:2px; background:var(--off-bg); }
.strip i.on { background:var(--accent); }
.stats { display:grid; grid-template-columns:repeat(auto-fit, minmax(150px, 1fr)); gap:12px; }
.stat b { display:block; font-size:20px; font-variant-numeric:tabular-nums; }
.stat span { color:var(--soft); font-size:13px; }
fieldset { border:1px solid var(--line); border-radius:12px; margin:14px 0; padding:10px 14px 12px; }
legend { font-weight:600; font-size:14px; padding:0 6px; }
.picks { display:grid; grid-template-columns:repeat(auto-fill, minmax(230px, 1fr)); gap:4px 14px; margin:6px 0; }
.picks label { color:var(--ink); }
details { margin-top:8px; }
summary { cursor:pointer; font-size:14px; }
.campaign { border-top:1px solid var(--line); padding:14px 0; }
.campaign:first-of-type { border-top:none; padding-top:0; }
.campaign p { margin:4px 0; }
.campaign b { font-size:16px; }
.tag.on { color:var(--work); background:var(--work-bg); }
.login { max-width:380px; margin:12vh auto 0; }
.login input { width:100%; margin:6px 0 12px; }
"#;

/// The start of every page, up to and with its header. `nav` is put at the header's end as it is.
fn head(page: &mut String, title: &str, refresh: bool, nav: &str) {
    page.push_str("<!DOCTYPE html>\n<html lang=\"tr\">\n<head>\n<meta charset=\"utf-8\">\n");
    if refresh {
        page.push_str("<meta http-equiv=\"refresh\" content=\"30\">\n");
    }
    page.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    let _ = writeln!(
        page,
        "<title>{}</title>\n<style>{STYLE}</style>",
        escape(title)
    );
    page.push_str("</head>\n<body>\n<main>\n<header>\n");
    page.push_str("<h1><a href=\"/\">AI Bridge <span>Ofis</span></a></h1>\n");
    page.push_str(nav);
    page.push_str("</header>\n");
}

/// The links at the end of a page's header. `csrf` is what the logout form carries; `session` says
/// whether there is one to log out of.
fn nav(csrf: &str, session: bool) -> String {
    let mut out = String::from(
        "<nav><a href=\"/\">Ofis</a><a href=\"/admin/campaigns\">Kampanyalar</a><a href=\"/admin/music\">Müzik kutusu</a><a href=\"/admin/foosball\">Langırt</a><a href=\"/admin/board\">Beyaz tahta</a><a href=\"/admin/organization\">Kurum ayarları</a><a href=\"/admin/settings\">Kurallar ve şifre</a>",
    );
    if session {
        let _ = write!(
            out,
            "<form method=\"post\" action=\"/admin/logout\"><input type=\"hidden\" name=\"csrf\" value=\"{}\">\
             <button class=\"link\">Çıkış</button></form>",
            escape(csrf)
        );
    }
    out.push_str("</nav>\n");
    out
}

/// What the last form did, read from the address it sent the browser back to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Notice {
    pub ok: Option<String>,
    pub err: Option<String>,
}

impl Notice {
    /// Reads `ok` and `err` of a query.
    pub fn of(fields: &[(String, String)]) -> Notice {
        let get = |name: &str| {
            crate::auth::field(fields, name)
                .filter(|text| !text.is_empty())
                .map(|text| text.chars().take(300).collect())
        };
        Notice {
            ok: get("ok"),
            err: get("err"),
        }
    }

    fn draw(&self, page: &mut String) {
        if let Some(text) = &self.err {
            let _ = writeln!(page, "<div class=\"notice err\">{}</div>", escape(text));
        }
        if let Some(text) = &self.ok {
            let _ = writeln!(page, "<div class=\"notice ok\">{}</div>", escape(text));
        }
    }
}

fn foot(page: &mut String) {
    page.push_str("</main>\n</body>\n</html>\n");
}

/// The marks after a person's name: admin, what the admin did to them, what looks off.
fn marks(person: &AdminPerson) -> String {
    let mut out = String::new();
    if person.admin {
        out.push_str("<span class=\"tag gold\">yönetici</span>");
    }
    let standing = &person.standing;
    for (on, label) in [
        (standing.banned, "uzaklaştırıldı"),
        (standing.frozen, "kazanç donduruldu"),
        (standing.hidden, "sıralama dışı"),
        (standing.muted, "susturuldu"),
    ] {
        if on {
            let _ = write!(out, "<span class=\"tag bad\">{label}</span>");
        }
    }
    for flag in &person.flags {
        let _ = write!(
            out,
            "<span class=\"tag flag\" title=\"{}\">{}</span>",
            flag.meaning(),
            flag.label()
        );
    }
    if person.left && !standing.banned {
        out.push_str("<span class=\"tag grey\">ofiste değil</span>");
    }
    if let Some(until) = &person.gone_until {
        let _ = write!(
            out,
            "<span class=\"tag grey\" title=\"{} gününde token bildiren bilgisayarı ofisten ayrıldı ya da silindi\">bilgisayarı ayrıldı</span>",
            day(until)
        );
    }
    out
}

fn person_link(id: &str) -> String {
    format!("/admin/person?id={}", encode_component(id))
}

/// The office with names: the room, today so far and the three periods. `tz` is the zone times are
/// shown in (the server's own).
pub fn dashboard(
    view: &AdminView,
    tz: &TimeZone,
    csrf: &str,
    session: bool,
    notice: &Notice,
) -> String {
    let mut page = String::with_capacity(16 * 1024);
    head(&mut page, "AI Bridge Ofis", true, &nav(csrf, session));
    let _ = writeln!(
        page,
        "<div class=\"meta\">Güncellendi: {} · sayfa 30 saniyede bir yenilenir</div>",
        clock(view.now, tz)
    );
    notice.draw(&mut page);

    page.push_str("<section class=\"card room\">\n");
    let online = view
        .people
        .iter()
        .filter(|p| p.state != RoomState::Offline)
        .count();
    let _ = writeln!(
        page,
        "<h2>Oda<small>{} kişi, {} masada · bir ada tıklayınca o kişinin sayfası açılır</small></h2>",
        view.people.len(),
        online
    );
    if view.people.is_empty() {
        page.push_str("<div class=\"empty\">Henüz kimse gelmedi.</div>\n");
    } else {
        page.push_str("<table>\n<tr><th>Ad</th><th>Durum</th>");
        page.push_str(
            "<th>Son görülme</th><th>Uygulama</th><th class=\"num\">Bugün bildirilen</th>",
        );
        page.push_str("<th class=\"num\">Bugün sayılan</th>");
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
            let raw = person.today_usage.tokens();
            let _ = writeln!(
                page,
                "<tr{}><td><a href=\"{}\">{}</a><span class=\"id\">{}</span>{}</td>\
                 <td><span class=\"pill {class}\" title=\"{} beri\">{label}</span></td>\
                 <td title=\"{}\">{}</td><td>{}</td><td class=\"num\">{}</td>\
                 <td class=\"num{}\">{}</td>\
                 <td class=\"num\" title=\"{} harcandı\">{}</td><td class=\"num\">{}</td></tr>",
                if person.listed { "" } else { " class=\"away\"" },
                escape(&person_link(&person.id)),
                escape(&person.name),
                escape(&person.id),
                marks(person),
                clock(person.since, tz),
                clock(person.last_seen, tz),
                ago(view.now, person.last_seen),
                escape(&apps.join(", ")),
                thousands(raw),
                if person.today_counted < raw {
                    " less"
                } else {
                    ""
                },
                thousands(person.today_counted),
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
    page.push_str("</section>\n");
    page.push_str("<p class=\"hint\">Sıralamalar sayılan tokenlarla yapılır: günlük tavanı aşan, dondurulmuş ya da silinmiş günlerin tokenları girmez.</p>\n");

    page.push_str("<section class=\"card\" style=\"margin-top:16px\">\n<h2>Yönetici kayıtları<small>son işlemler</small></h2>\n");
    log_table(&mut page, &view.log, 30, view.now, tz, true);
    page.push_str("</section>\n");
    foot(&mut page);
    page
}

fn log_table(
    page: &mut String,
    log: &[LogEntry],
    most: usize,
    now: u64,
    tz: &TimeZone,
    with_target: bool,
) {
    if log.is_empty() {
        page.push_str("<div class=\"empty\">Henüz bir işlem yapılmadı.</div>\n");
        return;
    }
    page.push_str("<table>\n");
    for entry in log.iter().take(most) {
        let target = if !with_target {
            String::new()
        } else if entry.target.is_empty() {
            "<td>ofis</td>".to_owned()
        } else {
            format!(
                "<td><a href=\"{}\">{}</a></td>",
                escape(&person_link(&entry.target)),
                escape(&entry.target)
            )
        };
        let _ = writeln!(
            page,
            "<tr><td title=\"{}\" style=\"white-space:nowrap\">{}</td>{target}<td>{}</td></tr>",
            clock(entry.at, tz),
            ago(now, entry.at),
            escape(&entry.what),
        );
    }
    page.push_str("</table>\n");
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
                    "<tr{}><td class=\"rank\">{}.</td><td><a href=\"{}\">{}</a></td><td class=\"num\">{}</td></tr>",
                    if row.rank == 1 { " class=\"first\"" } else { "" },
                    row.rank,
                    escape(&person_link(&row.id)),
                    escape(&row.name),
                    thousands(row.tokens),
                );
            }
            page.push_str("</table>\n");
        }
    }
    page.push_str("</div>\n");
}

/// The start of a form that does `action` to `id`, with whatever `more` hidden fields it needs.
fn act_form(id: &str, csrf: &str, action: &str, more: &[(&str, &str)], class: &str) -> String {
    let mut out = format!(
        "<form method=\"post\" action=\"/admin/act\" class=\"{class}\">\
         <input type=\"hidden\" name=\"csrf\" value=\"{}\">\
         <input type=\"hidden\" name=\"id\" value=\"{}\">\
         <input type=\"hidden\" name=\"action\" value=\"{action}\">",
        escape(csrf),
        escape(id)
    );
    for (name, value) in more {
        let _ = write!(
            out,
            "<input type=\"hidden\" name=\"{name}\" value=\"{}\">",
            escape(value)
        );
    }
    out
}

/// A switch of the person's standing: one button that turns it the other way. `words` are what the
/// button says to turn it on, what it says to turn it off, and what the switch does.
fn switch(page: &mut String, id: &str, csrf: &str, action: &str, on: bool, words: [&str; 3]) {
    let [turn_on, turn_off, what] = words;
    let _ = writeln!(
        page,
        "{}<button class=\"{}\">{}</button><span class=\"hint\" style=\"margin:0\">{what}</span></form>",
        act_form(id, csrf, action, &[("on", if on { "0" } else { "1" })], "row"),
        if on { "quiet" } else { "" },
        if on { turn_off } else { turn_on },
    );
}

/// The 24 hours of a day on the server's clock, lit where the day's tokens grew.
fn hour_strip(hours: u32, ahead: i32) -> String {
    let mut out = String::from("<span class=\"strip\">");
    let mut count = 0;
    for local in 0..24i32 {
        let utc = (local - ahead).rem_euclid(24);
        let on = hours & (1 << utc) != 0;
        count += u32::from(on);
        let _ = write!(
            out,
            "<i{} title=\"{local:02}:00\"></i>",
            if on { " class=\"on\"" } else { "" }
        );
    }
    let _ = write!(out, "</span> <span class=\"id\">{count} saat</span>");
    out
}

/// One person: what the office knows of them and everything the admin can do.
pub fn person_page(
    detail: &AdminDetail,
    now: u64,
    tz: &TimeZone,
    csrf: &str,
    session: bool,
    notice: &Notice,
) -> String {
    let person = &detail.person;
    let id = person.id.as_str();
    let mut page = String::with_capacity(24 * 1024);
    head(
        &mut page,
        &format!("{} · AI Bridge Ofis", person.name),
        false,
        &nav(csrf, session),
    );
    notice.draw(&mut page);

    page.push_str("<section class=\"card\">\n");
    let (class, label) = state_label(person.state);
    let _ = writeln!(
        page,
        "<h2>{}<span class=\"id\">{}</span>{}</h2>",
        escape(&person.name),
        escape(id),
        marks(person)
    );
    let _ = writeln!(
        page,
        "<p class=\"meta\"><span class=\"pill {class}\">{label}</span> · ilk görülme {} · son görülme {}</p>",
        if person.first_seen == 0 { "—".to_owned() } else { clock(person.first_seen, tz) },
        if person.last_seen == 0 { "—".to_owned() } else { format!("{} ({})", clock(person.last_seen, tz), ago(now, person.last_seen)) },
    );
    page.push_str("<div class=\"stats\">\n");
    // What came with gifts is shown only once something did.
    let received = (person.received > 0).then_some((person.received, "hediyelerle gelen"));
    for (value, label) in [
        Some((person.balance, "harcanabilir")),
        Some((detail.earned, "sayılan (toplam)")),
        Some((person.spent, "harcanan")),
        received,
        Some((person.granted, "yöneticinin verdiği")),
        Some((person.taken, "yöneticinin aldığı")),
        Some((person.today_usage.tokens(), "bugün bildirilen")),
        Some((person.today_counted, "bugün sayılan")),
    ]
    .into_iter()
    .flatten()
    {
        let _ = writeln!(
            page,
            "<div class=\"stat\"><b>{}</b><span>{label}</span></div>",
            thousands(value)
        );
    }
    page.push_str("</div>\n");
    for flag in &person.flags {
        let _ = writeln!(
            page,
            "<p class=\"hint\"><span class=\"tag flag\" style=\"margin-left:0\">{}</span> {}</p>",
            flag.label(),
            flag.meaning()
        );
    }
    if !person.installs.is_empty() {
        page.push_str("<h3>Bilgisayarları</h3>\n<table>\n");
        for install in &person.installs {
            let _ = writeln!(
                page,
                "<tr><td>{}</td><td>{}</td><td>{}</td><td title=\"{}\">{}</td>\
                 <td class=\"act num\">{}<button class=\"small danger\">Sil</button></form></td></tr>",
                escape(&install.install),
                escape(install.app.as_deref().unwrap_or("sürüm yok")),
                if install.online { "odada" } else { "kapalı" },
                clock(install.last_seen, tz),
                ago(now, install.last_seen),
                act_form(id, csrf, "forgetInstall", &[("install", &install.install)], "inline"),
            );
        }
        page.push_str("</table>\n<p class=\"hint\">Silinen bilgisayarın yalnızca kaydı gider; kişinin tokenları ve eşyaları kalır. Hâlâ ofise bağlı bir bilgisayar silinirse kısa süre sonra kendiliğinden geri gelir. Son bilgisayarı da silinen kişi, yeniden bağlanana kadar odada ve sıralamada görünmez.</p>\n");
    }
    if let Some(until) = &person.gone_until {
        let _ = writeln!(
            page,
            "<p class=\"hint\">Listede olmayan bir bilgisayarı daha var: {} gününe kadar token bildirdi. Ya bu sayfadan silindi ya da ofisten ayrıldı: o bilgisayarda ofis kapatılmış veya sunucunun adresi değiştirilmiş. Son görülme ve sürüm, listede kalan bilgisayarlarındır; öteki, ofise yeniden bağlanınca burada görünür.</p>",
            day(until)
        );
    }
    page.push_str("</section>\n");

    page.push_str("<div class=\"cols\">\n");

    // Tokens.
    page.push_str("<section class=\"card\">\n<h2>Tokenlar</h2>\n");
    let _ = writeln!(
        page,
        "{}<label>Token ver <input type=\"text\" name=\"tokens\" placeholder=\"1.000.000\" size=\"12\" required></label>\
         <button>Ver</button></form>",
        act_form(id, csrf, "grant", &[], "row")
    );
    let _ = writeln!(
        page,
        "{}<label>Token al <input type=\"text\" name=\"tokens\" placeholder=\"1.000.000\" size=\"12\" required></label>\
         <button class=\"danger\">Al</button></form>",
        act_form(id, csrf, "take", &[], "row")
    );
    let _ = writeln!(
        page,
        "{}<button class=\"quiet\">Günleri tavana göre yeniden say</button></form>\
         <p class=\"hint\">Tutulan her günü şimdiki günlük tavana göre baştan sayar; tavandan önce birikmiş fazlalık böyle geri alınır. Silinmiş günler silinmiş kalır.</p>",
        act_form(id, csrf, "recount", &[], "row")
    );
    let _ = writeln!(
        page,
        "{}<button class=\"danger\">Bütün günlerini sil</button></form>\
         <p class=\"hint\">Tutulan günlerin hiçbiri sayılmaz: kazancı ve sıralamadaki yeri sıfırlanır. Harcadıkları ve eşyaları kalır.</p>",
        act_form(id, csrf, "voidAll", &[], "row")
    );
    let _ = writeln!(
        page,
        "{}<button class=\"danger\">Cüzdanı sıfırla</button></form>\
         <p class=\"hint\">Tokenları, harcamaları, masasındaki ve ofisteki bütün eşyaları gider. Geri alınamaz.</p>",
        act_form(id, csrf, "resetWallet", &[], "row")
    );
    page.push_str("</section>\n");

    // Standing.
    let standing = &person.standing;
    page.push_str("<section class=\"card\">\n<h2>Durumu</h2>\n");
    switch(
        &mut page,
        id,
        csrf,
        "freeze",
        standing.frozen,
        [
            "Kazancı dondur",
            "Kazancı aç",
            "Dondurulunca harcadığı tokenlar ne cüzdana ne sıralamaya girer.",
        ],
    );
    switch(
        &mut page,
        id,
        csrf,
        "hide",
        standing.hidden,
        [
            "Sıralamadan çıkar",
            "Sıralamaya al",
            "Sıralamada görünmez; cüzdanı etkilenmez.",
        ],
    );
    switch(
        &mut page,
        id,
        csrf,
        "mute",
        standing.muted,
        [
            "Sohbette sustur",
            "Sohbette konuştur",
            "Ofis sohbetine yazamaz.",
        ],
    );
    switch(
        &mut page,
        id,
        csrf,
        "ban",
        standing.banned,
        [
            "Ofisten uzaklaştır",
            "Ofise geri al",
            "Odadan çıkar ve geri gelemez; cüzdanı durur.",
        ],
    );
    switch(
        &mut page,
        id,
        csrf,
        "admin",
        person.admin,
        [
            "Yönetici yap",
            "Yöneticilikten al",
            "Yöneticiye özel eşyaları alıp takabilir, adının yanında taç görünür.",
        ],
    );
    let _ = writeln!(
        page,
        "<h3>Not</h3>{}<textarea name=\"note\" maxlength=\"500\" placeholder=\"Yalnızca bu sayfada görünür\">{}</textarea>\
         <button class=\"quiet\">Notu kaydet</button></form>",
        act_form(id, csrf, "note", &[], ""),
        escape(&standing.note)
    );
    page.push_str("</section>\n");
    page.push_str("</div>\n");

    // Days.
    page.push_str("<section class=\"card\" style=\"margin-top:16px\">\n<h2>Günleri<small>son 31 gün · saatler sunucunun saatiyle</small></h2>\n");
    if detail.days.is_empty() {
        page.push_str("<div class=\"empty\">Hiç token bildirmedi.</div>\n");
    } else {
        let ahead = hours_ahead(now, tz);
        page.push_str("<table>\n<tr><th>Gün</th><th class=\"num\">Bildirilen</th><th class=\"num\">Sayılan</th><th>Arttığı saatler</th><th></th></tr>\n");
        for row in &detail.days {
            let button = if row.voided {
                format!(
                    "{}<button class=\"small quiet\">Geri say</button></form>",
                    act_form(id, csrf, "restoreDay", &[("day", &row.day)], "inline")
                )
            } else {
                format!(
                    "{}<button class=\"small danger\">Sil</button></form>",
                    act_form(id, csrf, "voidDay", &[("day", &row.day)], "inline")
                )
            };
            let _ = writeln!(
                page,
                "<tr{}><td>{}</td><td class=\"num\">{}</td><td class=\"num{}\">{}</td><td class=\"act\">{}</td><td class=\"act num\">{button}</td></tr>",
                if row.voided { " class=\"struck\"" } else { "" },
                day(&row.day),
                thousands(row.raw),
                if row.counted < row.raw { " less" } else { "" },
                thousands(row.counted),
                hour_strip(row.hours, ahead),
            );
        }
        page.push_str("</table>\n");
    }
    page.push_str("</section>\n");

    // Things.
    page.push_str("<div class=\"cols\">\n<section class=\"card\">\n<h2>Masası ve giysileri</h2>\n");
    if detail.owned.is_empty() {
        page.push_str("<div class=\"empty\">Hiç eşyası yok.</div>\n");
    } else {
        page.push_str("<table>\n");
        for owned in &detail.owned {
            let on = match (owned.equipped, owned.area) {
                (false, _) => "",
                (true, Area::Wear) => "<span class=\"tag grey\">giyili</span>",
                (true, _) => "<span class=\"tag grey\">masada</span>",
            };
            // More than one of a desk's thing: taking it takes every one, each with its price back.
            let count = if owned.count > 1 {
                format!("<span class=\"tag grey\">{} tane</span>", owned.count)
            } else {
                String::new()
            };
            let _ = writeln!(
                page,
                "<tr><td>{}{}{}</td><td class=\"num\">{}</td><td class=\"num\">{}<button class=\"small quiet\">İade ederek al</button></form> \
                 {}<button class=\"small danger\">İadesiz al</button></form></td></tr>",
                escape(&owned.item),
                count,
                on,
                thousands(owned.price),
                act_form(id, csrf, "takeItem", &[("item", &owned.item), ("refund", "1")], "inline"),
                act_form(id, csrf, "takeItem", &[("item", &owned.item)], "inline"),
            );
        }
        page.push_str("</table>\n");
    }
    if !detail.giveable.is_empty() {
        let _ = write!(
            page,
            "{}<label>Eşya ver <select name=\"item\">",
            act_form(id, csrf, "giveItem", &[], "row")
        );
        for item in &detail.giveable {
            let _ = write!(page, "<option>{}</option>", escape(item));
        }
        page.push_str("</select></label><button>Ver</button></form>\n");
    }
    let _ = writeln!(
        page,
        "{}<button class=\"quiet\">Masasını boşalt</button></form>{}<button class=\"quiet\">Görünümünü sıfırla</button></form>\
         <p class=\"hint\">Masayı boşaltmak giysilere dokunmaz; görünümü sıfırlamak giysileri de çıkarır. İkisinde de eşyalar onun kalır. \
         Birkaç tanesi olan bir eşyayı almak hepsini alır; iade her biri için yapılır. Sahip olduğu bir masa eşyasını vermek bir tane daha verir.</p>",
        act_form(id, csrf, "clearDesk", &[], "row"),
        act_form(id, csrf, "resetLook", &[], "row"),
    );
    if !detail.look.is_empty() {
        let look: Vec<String> = detail
            .look
            .iter()
            .map(|(key, value)| format!("{}: {}", escape(key), escape(value)))
            .collect();
        let _ = writeln!(page, "<p class=\"hint\">Görünümü: {}</p>", look.join(", "));
    }
    page.push_str("</section>\n<section class=\"card\">\n<h2>Ofisteki eşyaları</h2>\n");
    if detail.things.is_empty() {
        page.push_str("<div class=\"empty\">Ofise bir şey almadı.</div>\n");
    } else {
        page.push_str("<table>\n");
        for thing in &detail.things {
            let number = thing.id.to_string();
            let _ = writeln!(
                page,
                "<tr><td>{}<span class=\"id\">#{}</span>{}</td><td class=\"num\">{}</td><td class=\"num\">{}<button class=\"small quiet\">İade ederek kaldır</button></form> \
                 {}<button class=\"small danger\">İadesiz kaldır</button></form></td></tr>",
                escape(&thing.item),
                thing.id,
                if thing.placed { "" } else { "<span class=\"tag grey\">kaldırılmış</span>" },
                thousands(thing.price),
                act_form(id, csrf, "removeThing", &[("thing", &number), ("refund", "1")], "inline"),
                act_form(id, csrf, "removeThing", &[("thing", &number)], "inline"),
            );
        }
        page.push_str("</table>\n");
    }
    page.push_str("</section>\n</div>\n");

    page.push_str(
        "<section class=\"card\" style=\"margin-top:16px\">\n<h2>Bu kişiye yapılanlar</h2>\n",
    );
    log_table(&mut page, &detail.log, 100, now, tz, false);
    page.push_str("</section>\n");

    let _ = writeln!(
        page,
        "<section class=\"card\">\n<h2>Tamamen sil</h2>\n{}<button class=\"danger\">Bu kişiyi ofisten tamamen sil</button></form>\
         <p class=\"hint\">Cüzdanı, eşyaları, görünümü, yeri ve durumu gider. Uzaklaştırılmış biri silinirse yeniden gelebilir. Geri alınamaz.</p>\n</section>",
        act_form(id, csrf, "forget", &[], "row")
    );
    foot(&mut page);
    page
}

/// How the password can be changed from the settings page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordForm {
    /// A password is set and kept in a file: ask for the old one and a new one.
    Change,
    /// No password is set: the pages open only from this machine. One is set where the server is
    /// started, since a file this page chose would not be read at the next start.
    Unset,
    /// The password came from the environment: it cannot be changed from here.
    Fixed,
}

/// The card of the office's theme, visitor, gifts and music box: one form to `POST /admin/scene`.
fn scene_card(page: &mut String, scene: &Scene, snowmen: usize, csrf: &str) {
    page.push_str("<section class=\"card\">\n<h2>Ofis teması, ziyaretçi ve hediyeler</h2>\n");
    let _ = write!(
        page,
        "<form method=\"post\" action=\"/admin/scene\">\
         <input type=\"hidden\" name=\"csrf\" value=\"{}\">\
         <h3>Tema</h3>",
        escape(csrf)
    );
    for (choice, label) in [
        (ThemeChoice::Auto, "Otomatik (15 Aralık – 6 Ocak yılbaşı)"),
        (ThemeChoice::Off, "Kapalı"),
        (ThemeChoice::NewYear, "Yılbaşı (hep açık)"),
    ] {
        let checked = if scene.theme == choice {
            " checked"
        } else {
            ""
        };
        let _ = write!(
            page,
            "<p><label><input type=\"radio\" name=\"theme\" value=\"{}\"{checked}> \
             {label}</label></p>",
            choice.code(),
        );
    }
    page.push_str("<p class=\"hint\">Tarihler sunucunun takvimine göredir. Tema herkesin odasında aynı anda değişir.</p>");
    let visitor = &scene.visitor;
    let _ = write!(
        page,
        "<h3>Ziyaretçi</h3>\
         <p><label>Adı<br><input type=\"text\" name=\"visitor\" value=\"{}\" placeholder=\"ziyaretçi yok\" maxlength=\"40\" size=\"24\"></label></p>\
         <p class=\"hint\">Boş bırakılırsa ziyaretçi gelmez. Ad, ziyaretçinin figürünün üstünde herkese görünür.</p><p>",
        escape(&visitor.name)
    );
    for day in 1..=7u8 {
        let _ = write!(
            page,
            "<label style=\"margin-right:12px\"><input type=\"checkbox\" name=\"day\" value=\"{day}\"{}> {}</label>",
            if visitor.days.contains(&day) { " checked" } else { "" },
            day_name(day),
        );
    }
    let _ = writeln!(
        page,
        "</p>\
         <p><label>Geliş saati<br><input type=\"number\" name=\"from\" min=\"0\" max=\"24\" value=\"{}\"></label> \
         <label>Gidiş saati<br><input type=\"number\" name=\"until\" min=\"0\" max=\"24\" value=\"{}\"></label></p>\
         <p class=\"hint\">Saatler sunucunun saatiyle, tam saat olarak: 9 ile 18, 09:00'da gelir ve 18:00'de gider demek; 24 gece yarısıdır.</p>\
         <p><label>Kaç dakikada bir konuşsun<br><input type=\"number\" name=\"talkMinutes\" min=\"0\" max=\"{}\" value=\"{}\"></label></p>\
         <p class=\"hint\">Ziyaretçi masaların yanında durmaya devam eder, ama bu süre içinde yalnızca bir kez konuşur. 0 hiç konuşmaz, 1 yanında durduğu herkese konuşur (yaklaşık dakikada bir).</p>\
         <h3>Hediyeler</h3>\
         <p><label><input type=\"checkbox\" name=\"gifts\" value=\"1\"{}> Hediyeler</label></p>\
         <p class=\"hint\">Açıkken herkes başkasına token karşılığı çay, kahve, simit gibi hediyeler gönderebilir; kapalıyken yenisi gönderilemez. Hediyenin fiyatının yarısı, aşağı yuvarlanarak, alanın cüzdanına geçer.</p>\
         <h3>Müzik kutusu</h3>\
         <p><label><input type=\"checkbox\" name=\"music\" value=\"1\"{}> Müzik kutusu</label></p>\
         <p class=\"hint\">Açıkken herkes tokenla aldığı jetonla listeden şarkı çaldırabilir ve şarkı AI Bridge'i açık olan herkeste çalar. Kapatınca müzik hemen durur; sırada bekleyen şarkıların jetonları geri verilir. Şarkıları <a href=\"/admin/music\">Müzik kutusu</a> sayfasından seçebilirsiniz.</p>\
         <h3>Ofis eşyaları</h3>\
         <p><label><input type=\"checkbox\" name=\"carry\" value=\"1\"{}> Eşyaları herkes taşıyabilir</label></p>\
         <p class=\"hint\">Açıkken ofiste gezen herkes eşyaları kucaklayıp başka yere koyabilir. Kapalıyken bir eşyayı yalnızca satın alan taşır. Eşyayı kaldırmak her zaman yalnızca satın alana aittir.</p>\
         <button>Kaydet</button></form>",
        visitor.from,
        visitor.until,
        MAX_TALK_MINUTES,
        visitor.talk_minutes,
        if scene.gifts { " checked" } else { "" },
        if scene.music { " checked" } else { "" },
        if scene.carry { " checked" } else { "" },
    );
    // A form of its own: melting is done at once, never with a save of the settings above.
    let _ = writeln!(
        page,
        "<h3>Kardan adamlar</h3>\
         <p>Şu an ofiste <b>{}</b> kardan adam var.</p>\
         <p class=\"hint\">Kardan adamları yalnızca oda yılbaşı temasındayken herkes yapabilir. Hiçbir yere kaydedilmezler: sunucu yeniden başlayınca ya da tema yılbaşından çıkınca erirler.</p>\
         <form method=\"post\" action=\"/admin/snow/clear\">\
         <input type=\"hidden\" name=\"csrf\" value=\"{}\">\
         <button>Kardan adamları erit</button></form>\n</section>",
        thousands(snowmen as u64),
        escape(csrf),
    );
}

/// The whiteboards (`GET /admin/board`): whether one may write and the admin's own words, and every
/// note with who wrote it, the reported ones first, each with what settles it (`POST /admin/board`).
pub fn board_page(
    rules: &board::Rules,
    notes: &[NoteAdmin],
    tz: &TimeZone,
    csrf: &str,
    session: bool,
    notice: &Notice,
) -> String {
    let mut page = String::with_capacity(8 * 1024);
    head(
        &mut page,
        "Beyaz tahta · AI Bridge Ofis",
        false,
        &nav(csrf, session),
    );
    notice.draw(&mut page);
    let token = escape(csrf);
    let _ = writeln!(
        page,
        "<section class=\"card\">\n<h2>Beyaz tahta</h2>\n\
         <form method=\"post\" action=\"/admin/board\">\
         <input type=\"hidden\" name=\"csrf\" value=\"{token}\">\
         <input type=\"hidden\" name=\"do\" value=\"rules\">\
         <p><label><input type=\"checkbox\" name=\"on\" value=\"1\"{}> Tahtaya yazılabilsin</label></p>\
         <p class=\"hint\">Açıkken herkes ofisteki beyaz tahtaya en çok {} karakterlik notlar yazabilir. Notu yazanın adı hep görünür. Bir kişinin bir tahtada en çok {} notu olur, bir tahta {} not alır ve notlar {} gün sonra kendiliğinden silinir. Sesi kapatılan kişi tahtaya da yazamaz.</p>\
         <h3>Yasaklı kelimeler</h3>\
         <p><label>Her satıra bir kelime<br><textarea name=\"words\" rows=\"6\" cols=\"40\">{}</textarea></label></p>\
         <p class=\"hint\">Küfürler zaten reddedilir; buraya yalnızca kendi eklemek istediklerinizi yazın. Sonuna * koyarsanız o harflerle başlayan her kelime reddedilir.</p>\
         <button>Kaydet</button></form>\n</section>",
        if rules.on { " checked" } else { "" },
        board::MAX_TEXT_CHARS,
        board::MAX_NOTES_EACH,
        board::MAX_NOTES,
        board::KEEP_MS / (24 * 60 * 60 * 1000),
        escape(&rules.words.join("\n")),
    );
    let _ = writeln!(
        page,
        "<section class=\"card\">\n<h2>Notlar <small>{}</small></h2>\n\
         <p class=\"hint\">{} farklı kişinin bildirdiği not, siz bakana kadar kimseye görünmez.</p>",
        thousands(notes.len() as u64),
        board::REPORTS_TO_HIDE,
    );
    if notes.is_empty() {
        page.push_str("<p>Tahtada not yok.</p>\n</section>\n");
        foot(&mut page);
        return page;
    }
    page.push_str("<table><thead><tr><th>Not</th><th>Yazan</th><th>Zaman</th><th>Bildirenler</th><th></th></tr></thead><tbody>\n");
    for row in notes {
        let note = &row.note;
        let button = |what: &str, label: &str| {
            format!(
                "<form method=\"post\" action=\"/admin/board\" style=\"display:inline\">\
                 <input type=\"hidden\" name=\"csrf\" value=\"{token}\">\
                 <input type=\"hidden\" name=\"do\" value=\"{what}\">\
                 <input type=\"hidden\" name=\"id\" value=\"{}\">\
                 <button>{label}</button></form>",
                note.id
            )
        };
        let mut told = escape(&row.reporters.join(", "));
        if note.hidden() {
            told.push_str(" <b>(gizli)</b>");
        }
        let _ = writeln!(
            page,
            "<tr><td>{}{}</td><td>{} ({})</td><td>{}</td><td>{told}</td><td>{}{}</td></tr>",
            escape(&note.text),
            if note.side == board::Side::Back {
                " <small>(arka yüz)</small>"
            } else {
                ""
            },
            escape(&row.name),
            escape(&note.by),
            clock(note.at, tz),
            if note.reports.is_empty() {
                String::new()
            } else {
                button("keep", "Kalsın") + " "
            },
            button("remove", "Sil"),
        );
    }
    let _ = writeln!(
        page,
        "</tbody></table>\n\
         <form method=\"post\" action=\"/admin/board\">\
         <input type=\"hidden\" name=\"csrf\" value=\"{token}\">\
         <input type=\"hidden\" name=\"do\" value=\"wipe\">\
         <button>Bütün notları sil</button></form>\n</section>",
    );
    foot(&mut page);
    page
}

/// The organization's settings (`GET /admin/organization`): the files that bring them, every value to
/// look at and change by hand, the agents and what forgets it all (`POST /admin/organization`).
pub fn organization_page(
    settings: &Organization,
    csrf: &str,
    session: bool,
    notice: &Notice,
) -> String {
    let mut page = String::with_capacity(16 * 1024);
    head(
        &mut page,
        "Kurum ayarları · AI Bridge Ofis",
        false,
        &nav(csrf, session),
    );
    notice.draw(&mut page);
    let form = |what: &str, more: &str| {
        format!(
            "<form method=\"post\" action=\"/admin/organization\"{more}>\
             <input type=\"hidden\" name=\"csrf\" value=\"{}\">\
             <input type=\"hidden\" name=\"do\" value=\"{what}\">",
            escape(csrf)
        )
    };
    let _ = writeln!(
        page,
        "<section class=\"card\">\n<h2>Kurum ayarları</h2>\n\
         <p>Buraya bir kez yüklediğiniz ayarları ofise bağlı her uygulama kendiliğinden alır; kimseye dosya kopyalatmanız gerekmez. Kişinin uygulamada kendi yazdığı adres ve ayarlar değişmez.</p>\
         <p class=\"hint\">Anahtar, şifre ya da token yüklemeyin: burada onlar için yer yoktur, herkes kendisininkini uygulamada girer. Bu ayarları ofise bağlanabilen herkes görebilir.</p>\n\
         {}\
         <p><label>Dosyalar (<code>organization.env</code> ve <code>agents</code> klasöründeki <code>.md</code> dosyaları; birden çok seçilebilir)<br>\
         <input type=\"file\" name=\"files\" accept=\".env,.md\" multiple required></label></p>\
         <button>Yükle</button></form>\n\
         <p class=\"hint\"><code>organization.env</code> aşağıdaki alanların hepsini yeniden doldurur. Aynı adlı ajan yenisiyle değişir, diğerleri kalır.</p>\n</section>",
        form("upload", " enctype=\"multipart/form-data\""),
    );

    let _ = writeln!(
        page,
        "<section class=\"card\">\n<h2>Değerler</h2>\n{}",
        form("save", "")
    );
    for (name, label, hint) in organization::FIELDS {
        let _ = write!(
            page,
            "<p><label>{}<br><input type=\"text\" name=\"{name}\" value=\"{}\" size=\"60\"></label></p>",
            escape(label),
            escape(&settings.shown(name)),
        );
        if !hint.is_empty() {
            let _ = write!(page, "<p class=\"hint\">{}</p>", escape(hint));
        }
    }
    page.push_str("<button>Kaydet</button></form>\n</section>\n");

    let _ = writeln!(
        page,
        "<section class=\"card\">\n<h2>Kurumun ajanları <small>{}</small></h2>",
        settings.agents.len()
    );
    if settings.agents.is_empty() {
        page.push_str("<p class=\"empty\">Henüz ajan yok.</p>\n");
    }
    for agent in &settings.agents {
        let _ = writeln!(
            page,
            "<details><summary>{}</summary><textarea readonly rows=\"12\">\n{}</textarea>\
             {}<input type=\"hidden\" name=\"agent\" value=\"{}\"><button class=\"small danger\">Bu ajanı sil</button></form></details>",
            escape(&agent.name),
            escape(&agent.text),
            form("remove-agent", " class=\"row\""),
            escape(&agent.name),
        );
    }
    page.push_str("</section>\n");
    if !settings.is_empty() {
        let _ = writeln!(
            page,
            "<section class=\"card\">\n<h2>Hepsini sil</h2>\n\
             <p class=\"hint\">Uygulamalar buradan aldıkları ayarları da bırakır.</p>\n\
             {}<button class=\"danger\">Kurum ayarlarını sil</button></form>\n</section>",
            form("wipe", "")
        );
    }
    foot(&mut page);
    page
}

/// The office's theme and visitor (`POST /admin/scene`), the snowmen standing now with the button
/// that melts them (`POST /admin/snow/clear`), the rules of fair play and the password.
#[allow(clippy::too_many_arguments)]
pub fn settings_page(
    rules: &Rules,
    scene: &Scene,
    snowmen: usize,
    version: &str,
    password: PasswordForm,
    csrf: &str,
    session: bool,
    notice: &Notice,
) -> String {
    let mut page = String::with_capacity(12 * 1024);
    head(
        &mut page,
        "Kurallar ve şifre · AI Bridge Ofis",
        false,
        &nav(csrf, session),
    );
    notice.draw(&mut page);

    scene_card(&mut page, scene, snowmen, csrf);

    page.push_str("<section class=\"card\">\n<h2>Hileye karşı kurallar</h2>\n");
    let _ = writeln!(
        page,
        "<form method=\"post\" action=\"/admin/rules\">\
         <input type=\"hidden\" name=\"csrf\" value=\"{}\">\
         <p><label>Günlük tavan (token)<br><input type=\"text\" name=\"dailyCap\" value=\"{}\" placeholder=\"tavan yok\" size=\"16\"></label></p>\
         <p class=\"hint\">Bir kişinin bir günde bildirdiği tokenların en çok bu kadarı cüzdanına ve sıralamaya sayılır. Boş bırakılırsa tavan olmaz.</p>\
         <p><label>Sayılan en eski uygulama sürümü<br><input type=\"text\" name=\"minApp\" value=\"{}\" placeholder=\"hepsi sayılır\" size=\"16\"></label></p>\
         <p class=\"hint\">Bundan eski bir uygulamanın bildirdiği tokenlar sayılmaz; kişi dükkânda güncellemesi gerektiğini görür. Zamanlanmış görevlerin ve bilgisayar başında değilken harcananların sayılmaması uygulamanın işidir: bu kuralları bilmeyen eski sürümleri burada dışarıda bırakın. Bu sunucunun sürümü {}.</p>\
         <p><label><input type=\"checkbox\" name=\"countsUnattended\" value=\"1\"{}> Bilgisayar başında kimse yokken harcananlar da sayılsın</label></p>\
         <p class=\"hint\">İşaretli değilken uygulama, bilgisayar yarım saattir kullanılmıyorken ajanın harcadığı tokenları saymaz. İşaretlerseniz sayar: uzun bir işi başlatıp kalkanların tokenları da cüzdana girer. Uygulamalar bunu sunucuya bir sonraki soruşlarında öğrenir ve o andan sonra harcananlara uygular. Zamanlanmış görevlerin harcadıkları her durumda sayılmaz.</p>\
         <button>Kuralları kaydet</button></form>",
        escape(csrf),
        rules.daily_cap.map(thousands).unwrap_or_default(),
        escape(rules.min_app.as_deref().unwrap_or_default()),
        escape(version),
        if rules.counts_unattended {
            " checked"
        } else {
            ""
        },
    );
    page.push_str("<p class=\"hint\">Kurallar kaydedildikten sonra gelen tokenlar için geçerlidir. Daha önce sayılmış olanı bir kişinin sayfasındaki “Günleri tavana göre yeniden say” geri alır.</p>\n</section>\n");

    page.push_str("<section class=\"card\">\n<h2>Yönetici şifresi</h2>\n");
    match password {
        PasswordForm::Fixed => page.push_str(
            "<p>Şifre sunucunun ortam değişkeninden geliyor; buradan değiştirilemez.</p>\n",
        ),
        PasswordForm::Unset => page.push_str(
            "<p>Henüz şifre yok: bu sayfalar yalnızca sunucunun kendi makinesinden açılıyor. Başka bilgisayarlardan girmek için sunucuyu <code>--admin-password-file</code> ile başlatın; dosyaya yazdığınız şifre ilk açılışta tuzlanmış özetiyle değiştirilir.</p>\n",
        ),
        PasswordForm::Change => {
            let _ = writeln!(
                page,
                "<form method=\"post\" action=\"/admin/password\">\
                 <input type=\"hidden\" name=\"csrf\" value=\"{}\">\
                 <p><label>Şimdiki şifre<br><input type=\"password\" name=\"current\" autocomplete=\"current-password\" required></label></p>\
                 <p><label>Yeni şifre (en az 8 karakter)<br><input type=\"password\" name=\"new\" autocomplete=\"new-password\" minlength=\"8\" required></label></p>\
                 <p><label>Yeni şifre, bir daha<br><input type=\"password\" name=\"again\" autocomplete=\"new-password\" minlength=\"8\" required></label></p>\
                 <button>Şifreyi değiştir</button></form>",
                escape(csrf)
            );
        }
    }
    page.push_str("<p class=\"hint\">Şifre hiçbir yerde kendisi olarak durmaz: dosyada yalnızca tuzlanmış özeti (PBKDF2-HMAC-SHA256) tutulur. Şifre değişince açık bütün oturumlar kapanır.</p>\n</section>\n");
    foot(&mut page);
    page
}

/// What the page of the music box's songs shows.
pub struct MusicPage<'a> {
    pub songs: &'a [Song],
    /// Whether the list is the admin's own, so the standard one can be put back.
    pub changed: bool,
    /// Per song that plays or waits, whether it plays now.
    pub on: &'a [(String, bool)],
    /// Whether the box is on at all (`Scene::music`).
    pub open: bool,
    pub coin_price: u64,
    /// What the form holds: a song to change, or what was refused; `link`, `title`, `artist`, `length`.
    pub form: [&'a str; 4],
}

/// The songs of the music box (`GET /admin/music`): a form that adds one (`POST /admin/music/song`) and
/// every song with a way to change it, to take it out (`POST /admin/music/remove`) and to put the
/// standard list back (`POST /admin/music/reset`).
pub fn music_page(view: &MusicPage, csrf: &str, session: bool, notice: &Notice) -> String {
    let mut page = String::with_capacity(16 * 1024);
    head(
        &mut page,
        "Müzik kutusu · AI Bridge Ofis",
        false,
        &nav(csrf, session),
    );
    notice.draw(&mut page);

    page.push_str("<section class=\"card\">\n<h2>Şarkı ekle ya da düzenle</h2>\n");
    let [link, title, artist, length] = view.form.map(escape);
    let _ = writeln!(
        page,
        "<form method=\"post\" action=\"/admin/music/song\">\
         <input type=\"hidden\" name=\"csrf\" value=\"{}\">\
         <p><label>YouTube bağlantısı<br><input type=\"text\" name=\"link\" value=\"{link}\" placeholder=\"https://www.youtube.com/watch?v=…\" size=\"52\" maxlength=\"300\" required style=\"max-width:100%\"></label></p>\
         <p class=\"side\"><label>Şarkı<br><input type=\"text\" name=\"title\" value=\"{title}\" maxlength=\"{MAX_SONG_TEXT}\" size=\"28\" required></label> \
         <label>Sanatçı<br><input type=\"text\" name=\"artist\" value=\"{artist}\" maxlength=\"{MAX_SONG_TEXT}\" size=\"24\" required></label> \
         <label>Süre<br><input type=\"text\" name=\"length\" value=\"{length}\" placeholder=\"3:45\" size=\"6\" maxlength=\"5\" required></label></p>\
         <button>Kaydet</button></form>",
        escape(csrf),
    );
    page.push_str("<p class=\"hint\">Sunucunun interneti olmadığı için şarkının adını ve süresini YouTube'dan kendisi alamaz: süreyi videoda gördüğünüz gibi yazın. Kısa yazarsanız şarkı yarıda kesilir, uzun yazarsanız sonunda sessizlik olur.</p>\n");
    page.push_str("<p class=\"hint\">Listede olan bir bağlantıyı yeniden kaydederseniz o şarkının bilgileri değişir. Bazı videoların sahibi YouTube dışında çalınmasına izin vermez; ekledikten sonra ofiste bir kez deneyin.</p>\n</section>\n");

    let _ = writeln!(
        page,
        "<section class=\"card\">\n<h2>Kutudaki şarkılar <small>{} şarkı, en çok {MAX_SONGS} · bir jeton {} token</small></h2>",
        view.songs.len(),
        thousands(view.coin_price),
    );
    if !view.open {
        page.push_str("<p>Müzik kutusu şu an kapalı, ofiste görünmüyor. <a href=\"/admin/settings\">Kurallar ve şifre</a> sayfasından açabilirsiniz.</p>\n");
    }
    if view.songs.is_empty() {
        page.push_str("<p class=\"empty\">Kutuda şarkı yok.</p>\n");
    } else {
        page.push_str("<div style=\"overflow-x:auto\"><table>\n<tr><th>Şarkı</th><th>Sanatçı</th><th class=\"num\">Süre</th><th></th></tr>\n");
        for song in view.songs {
            let mark = match view.on.iter().find(|(id, _)| *id == song.id) {
                Some((_, true)) => "<span class=\"tag gold\">çalıyor</span>",
                Some((_, false)) => "<span class=\"tag grey\">sırada</span>",
                None => "",
            };
            let length = length_text(song.seconds);
            let watch = format!("https://www.youtube.com/watch?v={}", song.video);
            let part = crate::auth::encode_component;
            let change = format!(
                "/admin/music?link={}&title={}&artist={}&length={}",
                part(&watch),
                part(&song.title),
                part(&song.artist),
                part(&length)
            );
            let _ = writeln!(
                page,
                "<tr><td>{}{mark}</td><td>{}</td><td class=\"num\">{length}</td>\
                 <td class=\"num\"><a href=\"{}\" target=\"_blank\" rel=\"noreferrer\">YouTube</a> · \
                 <a href=\"{}\">Düzenle</a> \
                 <form method=\"post\" action=\"/admin/music/remove\" class=\"inline\">\
                 <input type=\"hidden\" name=\"csrf\" value=\"{}\">\
                 <input type=\"hidden\" name=\"song\" value=\"{}\">\
                 <button class=\"quiet small\">Sil</button></form></td></tr>",
                escape(&song.title),
                escape(&song.artist),
                escape(&watch),
                escape(&change),
                escape(csrf),
                escape(&song.id),
            );
        }
        page.push_str("</table></div>\n");
    }
    page.push_str("<p class=\"hint\">Çalan bir şarkıyı silerseniz herkeste durur. Sırada bekleyeni silerseniz jetonu geri verilir ve arkasındakiler öne gelir.</p>\n");
    if view.changed {
        let _ = writeln!(
            page,
            "<form method=\"post\" action=\"/admin/music/reset\">\
             <input type=\"hidden\" name=\"csrf\" value=\"{}\">\
             <p><button class=\"quiet\">Standart listeye dön</button></p></form>\
             <p class=\"hint\">Eklediğiniz ve değiştirdiğiniz şarkılar gider, sunucuyla gelen liste geri gelir.</p>",
            escape(csrf)
        );
    } else {
        page.push_str("<p class=\"hint\">Bu, sunucuyla gelen standart liste. İlk değişiklikten sonra liste sizin olur; sunucu güncellemeleri ona dokunmaz.</p>\n");
    }
    page.push_str("</section>\n");
    foot(&mut page);
    page
}

/// The names of the shop's areas over the lists of its things.
const AREAS: [(Area, &str); 4] = [
    (Area::Desk, "Masa eşyaları"),
    (Area::Wear, "Kıyafetler"),
    (Area::Room, "Ofis eşyaları"),
    (Area::Gift, "Hediyeler"),
];

/// The campaigns (`GET /admin/campaigns`): every one with where it stands and what came of it, with a
/// switch (`POST /admin/campaigns/switch`) and a way to delete it (`POST /admin/campaigns/remove`), and
/// the form that adds one or changes the one `id` names (`POST /admin/campaigns`), holding `offer`.
pub fn campaigns_page(
    state: &State,
    id: Option<u64>,
    offer: &Offer,
    csrf: &str,
    session: bool,
    notice: &Notice,
) -> String {
    let mut page = String::with_capacity(32 * 1024);
    head(
        &mut page,
        "Kampanyalar · AI Bridge Ofis",
        false,
        &nav(csrf, session),
    );
    notice.draw(&mut page);
    let campaigns = state.campaigns();
    let _ = writeln!(
        page,
        "<section class=\"card\">\n<h2>Kampanyalar <small>{} kampanya, en çok {MAX_CAMPAIGNS}</small></h2>",
        campaigns.len()
    );
    if campaigns.is_empty() {
        page.push_str("<p class=\"empty\">Henüz kampanya yok. Aşağıdaki formla ekleyin ya da hazır yılbaşı kampanyasından başlayın.</p>\n");
    }
    for campaign in campaigns.iter().rev() {
        campaign_row(&mut page, state, campaign, csrf);
    }
    page.push_str("<p><a href=\"/admin/campaigns?template=newyear#form\">Hazır yılbaşı kampanyasını forma doldur</a></p>\n");
    page.push_str("<p class=\"hint\">İndirimler üst üste binmez: bir eşyayı birkaç kampanya kapsıyorsa en yüksek indirim geçerlidir. Kampanya bitince fiyatlar eski hâline döner, alınan ve verilen eşyalar sahibinde kalır.</p>\n</section>\n");
    campaign_form(&mut page, state.catalog(), id, offer, csrf);
    foot(&mut page);
    page
}

/// What the foosball table's page shows.
pub struct FoosballPage<'a> {
    pub rules: &'a crate::foosball::Rules,
    /// Everyone who can be chosen, id and name, in the order they are listed.
    pub people: &'a [(String, String)],
    /// What the share has brought so far, in all.
    pub shared: u64,
    pub coin_price: u64,
    /// How many tables stand in the office.
    pub tables: usize,
}

/// The foosball table (`GET /admin/foosball`): whether it is open, and who gets how much of each coin
/// played there, in one form to the same address.
pub fn foosball_page(view: &FoosballPage, csrf: &str, session: bool, notice: &Notice) -> String {
    let mut page = String::with_capacity(8 * 1024);
    head(
        &mut page,
        "Langırt · AI Bridge Ofis",
        false,
        &nav(csrf, session),
    );
    notice.draw(&mut page);
    let rules = view.rules;
    let _ = write!(
        page,
        "<section class=\"card\">\n<h2>Langırt <small>bir jeton {} token · ofiste {} masa</small></h2>\n\
         <form method=\"post\" action=\"/admin/foosball\">\
         <input type=\"hidden\" name=\"csrf\" value=\"{}\">\
         <p><label><input type=\"checkbox\" name=\"on\" value=\"1\"{}> Langırt oynanabilsin</label></p>\
         <p class=\"hint\">Oyun bir jeton ister; jeton müzik kutusununkiyle aynıdır. Bilgisayara karşı oyunda jetonu oynayan, başkasına karşı maçta çağıran verir. Kapatınca süren maçlar biter.</p>\
         <h3>Jetonların payı</h3>\
         <p class=\"side\"><label>Kime<br><select name=\"keeper\"><option value=\"\">Kimse (pay yok)</option>",
        thousands(view.coin_price),
        view.tables,
        escape(csrf),
        if rules.on { " checked" } else { "" },
    );
    // Someone who left the office keeps the share until the admin chooses again.
    let left = (!rules.keeper.is_empty() && !view.people.iter().any(|(id, _)| *id == rules.keeper))
        .then(|| (rules.keeper.clone(), rules.keeper.clone()));
    for (id, name) in view.people.iter().chain(left.iter()) {
        let _ = write!(
            page,
            "<option value=\"{}\"{}>{} ({})</option>",
            escape(id),
            if *id == rules.keeper { " selected" } else { "" },
            escape(name),
            escape(id),
        );
    }
    let each = view.coin_price / 100 * u64::from(rules.share);
    let _ = writeln!(
        page,
        "</select></label> \
         <label>Pay (%)<br><input type=\"number\" name=\"share\" min=\"0\" max=\"100\" value=\"{}\" required></label></p>\
         <p class=\"hint\">Langırtta harcanan her jetonun fiyatının bu kadarı, jeton harcandığı anda seçtiğiniz kişinin cüzdanına geçer: şu anki payla jeton başına {} token. Kişi kendi harcadığı jetondan pay almaz. Uygulamada kimin pay aldığı herkese görünür.</p>\
         <button>Kaydet</button></form>\
         <p>Bugüne kadar dağıtılan pay: <b>{}</b> token.</p>\n</section>",
        rules.share,
        thousands(each),
        thousands(view.shared),
    );
    foot(&mut page);
    page
}

/// One campaign of the list.
fn campaign_row(page: &mut String, state: &State, campaign: &Campaign, csrf: &str) {
    let offer = &campaign.offer;
    let (class, label) = match state.campaign_status(campaign) {
        Status::Running => ("on", "sürüyor"),
        Status::Waiting => ("flag", "bekliyor"),
        Status::Over => ("grey", "bitti"),
        Status::Off => ("grey", "kapalı"),
    };
    let days = match (&offer.from, &offer.until) {
        (Some(from), Some(until)) => format!("{} – {}", day(from), day(until)),
        (Some(from), None) => format!("{} gününden başlayarak", day(from)),
        (None, Some(until)) => format!("{} gününün sonuna kadar", day(until)),
        (None, None) => "tarih sınırı yok".to_owned(),
    };
    let theme = if offer.when == When::NewYear {
        " · yalnız yılbaşı teması açıkken"
    } else {
        ""
    };
    let _ = writeln!(
        page,
        "<div class=\"campaign\"><p><b>{}</b><span class=\"tag {class}\">{label}</span></p>\
         <p>{}</p><p class=\"meta\">{days}{theme}</p>",
        escape(&offer.name),
        escape(&summary(offer, state.catalog())),
    );
    let spent = campaign
        .people
        .values()
        .fold(0u64, |sum, tally| sum.saturating_add(tally.spent));
    let buyers = campaign
        .people
        .values()
        .filter(|tally| tally.spent > 0)
        .count();
    let _ = write!(
        page,
        "<p class=\"meta\">{buyers} kişi {} token harcadı",
        thousands(spent)
    );
    for freebie in &offer.freebies {
        let given = campaign
            .people
            .values()
            .filter(|tally| tally.got.contains(&freebie.item))
            .count();
        let _ = write!(
            page,
            " · {}: {given} kişiye verildi",
            escape(&thing_name(&freebie.item, state.catalog()))
        );
    }
    page.push_str("</p>\n");
    let (to, word) = if offer.on {
        ("0", "Kapat")
    } else {
        ("1", "Aç")
    };
    let _ = writeln!(
        page,
        "<form method=\"post\" action=\"/admin/campaigns/switch\" class=\"inline\">\
         <input type=\"hidden\" name=\"csrf\" value=\"{csrf}\"><input type=\"hidden\" name=\"id\" value=\"{id}\">\
         <input type=\"hidden\" name=\"on\" value=\"{to}\"><button class=\"small\">{word}</button></form> \
         <a href=\"/admin/campaigns?edit={id}#form\">Düzenle</a> \
         <form method=\"post\" action=\"/admin/campaigns/remove\" class=\"inline\">\
         <input type=\"hidden\" name=\"csrf\" value=\"{csrf}\"><input type=\"hidden\" name=\"id\" value=\"{id}\">\
         <button class=\"quiet small\">Sil</button></form></div>",
        csrf = escape(csrf),
        id = campaign.id,
    );
}

fn ticked(on: bool) -> &'static str {
    if on {
        " checked"
    } else {
        ""
    }
}

/// The form of a campaign: its name and days, the discount with what it covers, and the freebies.
fn campaign_form(page: &mut String, catalog: &Catalog, id: Option<u64>, offer: &Offer, csrf: &str) {
    let title = if id.is_some() {
        "Kampanyayı düzenle"
    } else {
        "Yeni kampanya"
    };
    let _ = writeln!(
        page,
        "<section class=\"card\" id=\"form\">\n<h2>{title}</h2>\n\
         <form method=\"post\" action=\"/admin/campaigns\">\
         <input type=\"hidden\" name=\"csrf\" value=\"{}\">",
        escape(csrf)
    );
    if let Some(id) = id {
        let _ = writeln!(page, "<input type=\"hidden\" name=\"id\" value=\"{id}\">");
    }
    let date = |key: &Option<String>| escape(key.as_deref().unwrap_or_default());
    let season = offer.when == When::NewYear;
    let _ = writeln!(
        page,
        "<p><label>Kampanyanın adı (ofistekiler görür)<br><input type=\"text\" name=\"name\" value=\"{}\" maxlength=\"{MAX_CAMPAIGN_NAME}\" size=\"40\" required style=\"max-width:100%\"></label></p>\
         <p class=\"side\"><label>Ne zaman<br><select name=\"when\">\
         <option value=\"always\"{}>Seçilen günlerde</option>\
         <option value=\"newyear\"{}>Yalnız yılbaşı teması açıkken</option></select></label> \
         <label>İlk gün<br><input type=\"date\" name=\"from\" value=\"{}\"></label> \
         <label>Son gün<br><input type=\"date\" name=\"until\" value=\"{}\"></label></p>\
         <p class=\"hint\">Günleri boş bırakırsanız sınır olmaz; ikisi de kampanyaya dahildir. Yılbaşı teması kendiliğinden 15 Aralık – 6 Ocak arasında açılır; <a href=\"/admin/settings\">Kurallar ve şifre</a> sayfasından elle de açabilirsiniz.</p>",
        escape(&offer.name),
        if season { "" } else { " selected" },
        if season { " selected" } else { "" },
        date(&offer.from),
        date(&offer.until),
    );

    let _ = writeln!(
        page,
        "<fieldset><legend>İndirim</legend>\
         <p><label>Yüzde kaç <input type=\"number\" name=\"percent\" min=\"0\" max=\"{MAX_PERCENT}\" value=\"{}\" style=\"width:5.5em\"></label></p>\
         <p class=\"hint\">İndirim istemiyorsanız 0 bırakın. Kapsadıklarını seçin:</p><div class=\"picks\">",
        offer.percent
    );
    for group in Group::EVERY {
        let _ = writeln!(
            page,
            "<label><input type=\"checkbox\" name=\"group\" value=\"{}\"{}> {}</label>",
            group.code(),
            ticked(offer.groups.contains(&group)),
            group.label()
        );
    }
    let _ = writeln!(
        page,
        "</div><details{}><summary>Tek tek eşya seç</summary>",
        if offer.items.is_empty() { "" } else { " open" }
    );
    for (area, name) in AREAS {
        let _ = writeln!(page, "<h3>{name}</h3><div class=\"picks\">");
        for item in catalog
            .items()
            .iter()
            .filter(|item| item.area == area && item.only.is_none())
        {
            let season = if item.season == Some(Season::NewYear) {
                " ❄"
            } else {
                ""
            };
            let _ = writeln!(
                page,
                "<label><input type=\"checkbox\" name=\"item\" value=\"{}\"{}> {}{season}</label>",
                escape(&item.id),
                ticked(offer.items.contains(&item.id)),
                escape(&thing_name(&item.id, catalog)),
            );
        }
        page.push_str("</div>\n");
    }
    page.push_str("</details></fieldset>\n");

    page.push_str("<fieldset><legend>Eşantiyonlar</legend><p class=\"hint\">Her kişiye bir kez verilir. Harcama 0 ya da boşsa ofise gelen herkes alır; değilse kampanya boyunca dükkânda bu kadar token harcayan alır.</p>\n");
    for row in 0..MAX_FREEBIES {
        let chosen = offer.freebies.get(row);
        let _ = write!(
            page,
            "<p class=\"side\"><label>{}. eşantiyon<br><select name=\"free{row}\"><option value=\"\">Yok</option>",
            row + 1
        );
        let option = |page: &mut String, id: &str| {
            let _ = write!(
                page,
                "<option value=\"{}\"{}>{}</option>",
                escape(id),
                if chosen.is_some_and(|freebie| freebie.item == id) {
                    " selected"
                } else {
                    ""
                },
                escape(&thing_name(id, catalog)),
            );
        };
        option(page, COIN);
        for (area, name) in AREAS {
            if area == Area::Gift {
                continue;
            }
            let _ = write!(page, "<optgroup label=\"{name}\">");
            for item in catalog
                .items()
                .iter()
                .filter(|item| item.area == area && may_be_given(&item.id, catalog))
            {
                option(page, &item.id);
            }
            page.push_str("</optgroup>");
        }
        let _ = writeln!(
            page,
            "</select></label> <label>Harcama (token)<br><input type=\"text\" name=\"at{row}\" value=\"{}\" placeholder=\"0\" size=\"14\" maxlength=\"20\"></label></p>",
            chosen.map_or_else(String::new, |freebie| thousands(freebie.at))
        );
    }
    let _ = writeln!(
        page,
        "</fieldset>\n<p><label><input type=\"checkbox\" name=\"on\" value=\"1\"{}> Kampanya açık</label></p>\
         <p><button>{}</button>{}</p></form>\n</section>",
        ticked(offer.on),
        if id.is_some() { "Kaydet" } else { "Kampanyayı ekle" },
        if id.is_some() {
            " <a href=\"/admin/campaigns\">Vazgeç</a>"
        } else {
            ""
        }
    );
}

/// The login page. `wait` is how many seconds this address has to wait after too many wrong
/// passwords, 0 when it may try.
pub fn login_page(wrong: bool, wait: u64) -> String {
    let mut page = String::with_capacity(4 * 1024);
    head(&mut page, "Giriş · AI Bridge Ofis", false, "");
    page.push_str("<section class=\"card login\">\n<h2>Yönetici girişi</h2>\n");
    if wait > 0 {
        let _ = writeln!(
            page,
            "<div class=\"notice err\">Çok fazla yanlış deneme. {} dakika sonra yeniden deneyin.</div>",
            wait.div_ceil(60).max(1)
        );
    } else if wrong {
        page.push_str("<div class=\"notice err\">Şifre yanlış.</div>\n");
    }
    page.push_str(
        "<form method=\"post\" action=\"/admin/login\">\
         <label>Şifre<br><input type=\"password\" name=\"password\" autocomplete=\"current-password\" autofocus required></label>\
         <button>Gir</button></form>\n</section>\n",
    );
    foot(&mut page);
    page
}

/// Flags as the admin's JSON names them, for a test and for whoever reads `/admin.json`.
pub fn flag_codes(flags: &[Flag]) -> Vec<&'static str> {
    flags
        .iter()
        .map(|flag| match flag {
            Flag::Held => "held",
            Flag::AllDay => "allDay",
            Flag::OldApp => "oldApp",
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::moderation::Act;
    use crate::protocol::parse_presence;
    use crate::state::State;

    fn office() -> (State, u64, jiff::civil::Date) {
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
        (state, now, today)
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
        let (mut state, now, today) = office();
        let page = dashboard(
            &state.admin_view(now, today),
            &TimeZone::UTC,
            "csrf-token",
            true,
            &Notice::default(),
        );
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
        assert!(page.contains("href=\"/admin/person?id=evil\""));
        assert!(
            page.contains("name=\"csrf\" value=\"csrf-token\""),
            "the logout form"
        );
    }

    #[test]
    fn the_pages_say_that_the_newest_computer_left() {
        let (mut state, now, today) = office();
        let body = serde_json::json!({
            "protocol": 1, "user": "evil", "name": "E", "install": "old", "state": "idle",
            "app": "0.80.0", "usage": { "2026-12-06": { "input": 10, "output": 0 } }
        });
        let presence = parse_presence(body.to_string().as_bytes()).unwrap();
        state.presence(&presence, now, today);
        let pages = |state: &mut State| {
            let detail = state.admin_detail("evil", now, today).unwrap();
            let person = person_page(&detail, now, &TimeZone::UTC, "t", true, &Notice::default());
            let view = state.admin_view(now, today);
            let office = dashboard(&view, &TimeZone::UTC, "t", true, &Notice::default());
            (office, person)
        };
        let (office, person) = pages(&mut state);
        assert!(!office.contains("bilgisayarı ayrıldı") && !person.contains("ofisten ayrıldı"));
        for install in ["i", "old"] {
            assert!(person.contains(&format!("name=\"install\" value=\"{install}\"")));
        }

        state.leave("evil", "i", now);
        let (office, person) = pages(&mut state);
        assert!(office.contains("bilgisayarı ayrıldı"), "{office}");
        assert!(
            person.contains("08.12.2026 gününe kadar token bildirdi"),
            "{person}"
        );
        assert!(person.contains("0.80.0"));
    }

    #[test]
    fn the_page_without_people_or_snapshot() {
        let today = jiff::civil::Date::new(2026, 12, 8).unwrap();
        let page = dashboard(
            &State::default().admin_view(5, today),
            &TimeZone::UTC,
            "",
            false,
            &Notice::default(),
        );
        assert!(page.contains("Henüz kimse gelmedi."));
        assert!(page.contains("Tablo henüz hazırlanmadı."));
        assert!(page.contains("Henüz bir işlem yapılmadı."));
        assert!(!page.contains("/admin/logout"), "nothing to log out of");
    }

    #[test]
    fn a_persons_page_has_a_form_for_everything_and_escapes_what_came() {
        let (mut state, now, today) = office();
        state
            .act("evil", Act::Note("<i>dikkat</i>".into()), now)
            .unwrap();
        state.act("evil", Act::Freeze(true), now).unwrap();
        state
            .act("evil", Act::GiveItem("lamp.lava".into()), now)
            .unwrap();
        let detail = state.admin_detail("evil", now, today).unwrap();
        let notice = Notice {
            ok: Some("<b>oldu</b>".into()),
            err: None,
        };
        let page = person_page(&detail, now, &TimeZone::UTC, "tok", true, &notice);
        assert!(
            !page.contains("<script>")
                && !page.contains("<i>dikkat</i>")
                && !page.contains("<b>oldu</b>")
        );
        assert!(page.contains("&lt;i&gt;dikkat&lt;/i&gt;"));
        assert!(page.contains("&lt;b&gt;oldu&lt;/b&gt;"));
        for action in [
            "grant",
            "take",
            "recount",
            "voidAll",
            "resetWallet",
            "freeze",
            "hide",
            "mute",
            "ban",
            "admin",
            "note",
            "voidDay",
            "takeItem",
            "giveItem",
            "clearDesk",
            "resetLook",
            "forgetInstall",
            "forget",
        ] {
            assert!(
                page.contains(&format!("name=\"action\" value=\"{action}\"")),
                "no form for {action}"
            );
        }
        assert!(page.contains("kazanç donduruldu"));
        assert!(
            page.contains("Kazancı aç"),
            "the switch offers the other way"
        );
        assert!(page.contains("name=\"day\" value=\"2026-12-08\""));
        assert!(page.contains("lamp.lava"));
        assert!(
            !page.contains("http-equiv=\"refresh\""),
            "a form must not vanish while typed in"
        );
        assert_eq!(
            page.matches("name=\"csrf\" value=\"tok\"").count(),
            page.matches("<form").count()
        );
    }

    #[test]
    fn the_settings_page_shows_the_theme_and_the_visitor_as_saved() {
        let scene = Scene {
            theme: ThemeChoice::NewYear,
            visitor: crate::scene::VisitorRule {
                name: "<b>Ada</b> \"&\"".into(),
                days: vec![1, 5],
                from: 10,
                until: 16,
                talk_minutes: 25,
            },
            gifts: false,
            music: false,
            carry: false,
        };
        let page = settings_page(
            &Rules::default(),
            &scene,
            3,
            "1",
            PasswordForm::Change,
            "tok",
            true,
            &Notice::default(),
        );
        assert!(page.contains("<h2>Ofis teması, ziyaretçi ve hediyeler</h2>"));
        assert!(
            page.find("Ofis teması, ziyaretçi ve hediyeler").unwrap()
                < page.find("Hileye karşı kurallar").unwrap(),
            "above the rules"
        );
        // In the same form, so the one save sends it with the rest; unticked while off.
        assert!(page.contains("name=\"gifts\" value=\"1\"> Hediyeler"));
        let form = page[page.find("action=\"/admin/scene\"").unwrap()..]
            .split("</form>")
            .next()
            .unwrap();
        assert!(form.contains("name=\"gifts\""), "inside the scene's form");
        assert!(form.contains("name=\"music\" value=\"1\"> Müzik kutusu"));
        assert!(form.contains("name=\"carry\" value=\"1\"> Eşyaları herkes"));
        // The snowmen in the same card, below the scene's form, with a form of their own.
        assert!(
            !form.contains("/admin/snow/clear"),
            "never melted by a save"
        );
        assert!(page.contains("Şu an ofiste <b>3</b> kardan adam var."));
        let melt = page[page.find("action=\"/admin/snow/clear\"").unwrap()..]
            .split("</form>")
            .next()
            .unwrap();
        assert!(melt.contains("name=\"csrf\" value=\"tok\""));
        assert!(melt.contains("<button>Kardan adamları erit</button>"));
        assert!(
            page.find("/admin/snow/clear").unwrap() < page.find("Hileye karşı kurallar").unwrap(),
            "in the season's card"
        );
        let on = settings_page(
            &Rules::default(),
            &Scene::default(),
            0,
            "1",
            PasswordForm::Change,
            "tok",
            true,
            &Notice::default(),
        );
        assert!(on.contains("name=\"gifts\" value=\"1\" checked> Hediyeler"));
        assert!(on.contains("name=\"music\" value=\"1\" checked> Müzik kutusu"));
        assert!(on.contains("name=\"carry\" value=\"1\" checked> Eşyaları herkes"));
        assert!(page.contains("action=\"/admin/scene\""));
        assert!(page.contains("name=\"theme\" value=\"newyear\" checked>"));
        assert!(page.contains("name=\"theme\" value=\"auto\">"));
        assert!(page.contains("Otomatik (15 Aralık – 6 Ocak yılbaşı)"));
        assert!(page.contains("Yılbaşı (hep açık)"));
        assert!(!page.contains("<b>Ada</b>"), "the name is escaped");
        assert!(page.contains(
            "name=\"visitor\" value=\"&lt;b&gt;Ada&lt;/b&gt; &quot;&amp;&quot;\" placeholder=\"ziyaretçi yok\""
        ));
        assert!(page.contains("name=\"day\" value=\"1\" checked> Pazartesi"));
        assert!(page.contains("name=\"day\" value=\"2\"> Salı"));
        assert!(page.contains("name=\"day\" value=\"5\" checked> Cuma"));
        assert!(page.contains("name=\"day\" value=\"7\"> Pazar"));
        assert_eq!(page.matches("name=\"day\"").count(), 7);
        assert!(page.contains("name=\"from\" min=\"0\" max=\"24\" value=\"10\""));
        assert!(page.contains("name=\"until\" min=\"0\" max=\"24\" value=\"16\""));
        assert!(form.contains("name=\"talkMinutes\" min=\"0\" max=\"240\" value=\"25\""));
        assert!(!page.contains("<script"), "no script on any page");
        assert_eq!(
            page.matches("name=\"csrf\" value=\"tok\"").count(),
            page.matches("<form").count()
        );
    }

    #[test]
    fn the_music_page_lists_the_songs_and_escapes_them() {
        let songs = [
            Song {
                id: "one".into(),
                title: "<b>Bir</b> & \"iki\"".into(),
                artist: "Ada".into(),
                video: "dQw4w9WgXcQ".into(),
                seconds: 185,
            },
            Song {
                id: "two".into(),
                title: "İkinci".into(),
                artist: "Can".into(),
                video: "aaaaaaaaaaa".into(),
                seconds: 60,
            },
        ];
        let view = MusicPage {
            songs: &songs,
            changed: true,
            on: &[("one".into(), true), ("two".into(), false)],
            open: true,
            coin_price: 2_000_000,
            form: ["\"><script>", "", "", "3:4"],
        };
        let page = music_page(&view, "tok", true, &Notice::default());
        assert!(
            !page.contains("<script") && !page.contains("<b>Bir"),
            "{page}"
        );
        assert!(page.contains("name=\"length\" value=\"3:4\""));
        assert!(page.contains("çalıyor</span>") && page.contains("sırada</span>"));
        assert!(page.contains("<td class=\"num\">3:05</td>"));
        assert!(page.contains("href=\"https://www.youtube.com/watch?v=dQw4w9WgXcQ\""));
        // Change opens the same page with the song in the form.
        assert!(page.contains("&amp;artist=Ada&amp;length=3%3A05\">Düzenle"));
        assert!(page.contains("name=\"song\" value=\"two\""));
        assert!(page.contains("/admin/music/reset"));
        assert_eq!(
            page.matches("name=\"csrf\" value=\"tok\"").count(),
            page.matches("<form").count()
        );
        assert!(!page.contains("şu an kapalı"));

        let empty = MusicPage {
            songs: &[],
            changed: false,
            on: &[],
            open: false,
            coin_price: 1,
            form: [""; 4],
        };
        let page = music_page(&empty, "tok", true, &Notice::default());
        assert!(page.contains("Kutuda şarkı yok.") && page.contains("şu an kapalı"));
        assert!(!page.contains("/admin/music/reset"), "nothing to put back");
        assert!(
            page.contains("href=\"/admin/music\">Müzik kutusu"),
            "in the header"
        );
    }

    #[test]
    fn worn_clothes_are_marked_apart_from_the_desk() {
        let (mut state, now, today) = office();
        state
            .act("evil", Act::GiveItem("lamp.lava".into()), now)
            .unwrap();
        state
            .act("evil", Act::GiveItem("hat.beret".into()), now)
            .unwrap();
        let detail = state.admin_detail("evil", now, today).unwrap();
        let page = person_page(
            &detail,
            now,
            &TimeZone::UTC,
            "tok",
            true,
            &Notice::default(),
        );
        assert!(page.contains("Masası ve giysileri"));
        assert!(page.contains("hat.beret<span class=\"tag grey\">giyili</span>"));
        assert!(page.contains("lamp.lava<span class=\"tag grey\">masada</span>"));
    }

    #[test]
    fn tokens_that_came_with_gifts_are_shown_once_some_did() {
        let (mut state, now, today) = office();
        let page = |state: &mut State| {
            let detail = state.admin_detail("evil", now, today).unwrap();
            person_page(
                &detail,
                now,
                &TimeZone::UTC,
                "tok",
                true,
                &Notice::default(),
            )
        };
        assert!(!page(&mut state).contains("hediyelerle gelen"), "none yet");
        state.wallets.get_mut("evil").unwrap().received = 1_500_000;
        assert!(page(&mut state)
            .contains("<div class=\"stat\"><b>1.500.000</b><span>hediyelerle gelen</span></div>"));
    }

    #[test]
    fn the_hour_strip_is_on_the_servers_clock() {
        // Bits 0 and 22 (UTC) are 03:00 and 01:00 three hours ahead.
        let strip = hour_strip(1 | (1 << 22), 3);
        assert!(strip.contains("<i class=\"on\" title=\"03:00\">"));
        assert!(strip.contains("<i class=\"on\" title=\"01:00\">"));
        assert!(strip.contains("<i title=\"00:00\">"));
        assert!(strip.contains("2 saat"));
        assert_eq!(strip.matches("<i").count(), 24);
    }

    #[test]
    fn the_settings_and_login_pages() {
        let rules = Rules {
            daily_cap: Some(30_000_000),
            min_app: Some("0.84.0".into()),
            counts_unattended: false,
        };
        let page = settings_page(
            &rules,
            &Scene::default(),
            0,
            "0.84.0",
            PasswordForm::Change,
            "tok",
            true,
            &Notice::default(),
        );
        assert!(page.contains("value=\"30.000.000\""));
        assert!(page.contains("value=\"0.84.0\""));
        assert!(page.contains("name=\"countsUnattended\" value=\"1\">"));
        assert!(page.contains("name=\"current\""));
        let unset = settings_page(
            &Rules {
                daily_cap: None,
                min_app: None,
                counts_unattended: true,
            },
            &Scene::default(),
            0,
            "1",
            PasswordForm::Unset,
            "tok",
            false,
            &Notice::default(),
        );
        assert!(!unset.contains("action=\"/admin/password\""));
        assert!(unset.contains("--admin-password-file"));
        assert!(unset.contains("name=\"dailyCap\" value=\"\""));
        assert!(unset.contains("name=\"countsUnattended\" value=\"1\" checked>"));
        let fixed = settings_page(
            &rules,
            &Scene::default(),
            0,
            "1",
            PasswordForm::Fixed,
            "tok",
            true,
            &Notice::default(),
        );
        assert!(!fixed.contains("action=\"/admin/password\""));

        let login = login_page(false, 0);
        assert!(login.contains("action=\"/admin/login\""));
        assert!(!login.contains("Şifre yanlış"));
        assert!(login_page(true, 0).contains("Şifre yanlış."));
        assert!(login_page(true, 599).contains("10 dakika"));
        assert_eq!(
            flag_codes(&[Flag::Held, Flag::AllDay, Flag::OldApp]),
            ["held", "allDay", "oldApp"]
        );
    }

    #[test]
    fn a_notice_is_read_from_the_query() {
        let fields = crate::auth::form_fields(b"id=x&ok=Oldu+bitti&err=");
        let notice = Notice::of(&fields);
        assert_eq!(notice.ok.as_deref(), Some("Oldu bitti"));
        assert_eq!(notice.err, None);
    }
}
