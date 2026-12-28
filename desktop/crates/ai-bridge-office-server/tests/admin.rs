//! The admin pages over real HTTP: the login and its session, the forms that change the office, the
//! rules of fair play as a client meets them, and the password that is kept only as a salted hash.
//! The server runs on a loopback port in this process; nothing leaves the machine.

use std::net::SocketAddr;
use std::sync::Arc;

use ai_bridge_office_server::auth::PasswordHash;
use ai_bridge_office_server::config::{AdminPassword, AdminSecret};
use ai_bridge_office_server::protocol::day_key;
use ai_bridge_office_server::{serve, Office};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Few rounds: a debug build would spend seconds on the real count, and the count is not what these
/// tests are about.
const ROUNDS: u32 = 1_000;

struct Reply {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("not JSON ({e}): {}", self.text()))
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name)
                .then(|| value.trim().to_string())
        })
    }

    /// The session token a `Set-Cookie` of this answer hands out.
    fn session(&self) -> Option<String> {
        let cookie = self.header("set-cookie")?;
        let value = cookie
            .split(';')
            .next()?
            .strip_prefix("aib_office_admin=")?;
        (!value.is_empty()).then(|| value.to_string())
    }

    /// The form token of a page.
    fn csrf(&self) -> String {
        let page = self.text();
        let mark = "name=\"csrf\" value=\"";
        let start = page.find(mark).expect("a form with its token") + mark.len();
        page[start..].split('"').next().unwrap().to_string()
    }
}

/// One request as a browser or the app would send it. `host` is the `Host` header; `cookie` a
/// session token.
async fn send(
    address: SocketAddr,
    method: &str,
    path: &str,
    host: &str,
    cookie: Option<&str>,
    content_type: &str,
    body: &[u8],
) -> Reply {
    let mut stream = TcpStream::connect(address).await.unwrap();
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
    if let Some(cookie) = cookie {
        head.push_str(&format!(
            "Cookie: theme=dark; aib_office_admin={cookie}\r\n"
        ));
    }
    if method == "POST" {
        head.push_str(&format!(
            "Content-Type: {content_type}\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(body).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("an answer with headers");
    let head = String::from_utf8(raw[..split].to_vec()).unwrap();
    let status = head
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .expect("a status code");
    Reply {
        status,
        head,
        body: raw[split + 4..].to_vec(),
    }
}

async fn get(address: SocketAddr, path: &str, cookie: Option<&str>) -> Reply {
    send(address, "GET", path, &address.to_string(), cookie, "", b"").await
}

/// Sends a form the way a browser does. Values here need no escaping beyond spaces.
async fn form(
    address: SocketAddr,
    path: &str,
    cookie: Option<&str>,
    fields: &[(&str, &str)],
) -> Reply {
    let body = fields
        .iter()
        .map(|(name, value)| format!("{name}={}", value.replace(' ', "+")))
        .collect::<Vec<_>>()
        .join("&");
    send(
        address,
        "POST",
        path,
        &address.to_string(),
        cookie,
        "application/x-www-form-urlencoded",
        body.as_bytes(),
    )
    .await
}

async fn api(address: SocketAddr, path: &str, body: &Value) -> Reply {
    send(
        address,
        "POST",
        path,
        &address.to_string(),
        None,
        "application/json",
        body.to_string().as_bytes(),
    )
    .await
}

fn today() -> String {
    day_key(jiff::Zoned::now().date())
}

fn install(user: &str) -> String {
    format!("install-of-{user}")
}

/// A beat of `user` whose app says it used `tokens` today.
async fn beat(address: SocketAddr, user: &str, app: &str, tokens: u64) -> Reply {
    api(
        address,
        "/v1/presence",
        &json!({
            "protocol": 1, "user": user, "name": user, "install": install(user),
            "state": "idle", "app": app,
            "usage": { today(): { "input": tokens, "output": 0 } }
        }),
    )
    .await
}

fn secret(password: &str) -> AdminSecret {
    AdminSecret {
        hash: PasswordHash::with_iterations(password, ROUNDS).unwrap(),
        file: None,
        replaced: None,
    }
}

struct Running {
    address: SocketAddr,
    stop: tokio::sync::oneshot::Sender<()>,
    server: tokio::task::JoinHandle<Result<(), String>>,
}

impl Running {
    async fn start(office: Office) -> Running {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(serve(Arc::new(office), listener, async {
            let _ = stopped.await;
        }));
        Running {
            address,
            stop,
            server,
        }
    }

    async fn stop(self) {
        self.stop.send(()).unwrap();
        self.server.await.unwrap().unwrap();
    }
}

/// Logs in and answers the session token.
async fn log_in(address: SocketAddr, password: &str) -> String {
    let reply = form(address, "/admin/login", None, &[("password", password)]).await;
    assert_eq!(reply.status, 303, "{}", reply.text());
    assert_eq!(reply.header("location").as_deref(), Some("/"));
    reply.session().expect("a session cookie")
}

fn person<'a>(admin: &'a Value, id: &str) -> &'a Value {
    admin["people"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["id"] == id)
        .unwrap_or_else(|| panic!("{id} is not on the admin page: {admin}"))
}

#[tokio::test]
async fn a_password_guards_the_admin_pages_even_from_this_machine() {
    let data = tempfile::tempdir().unwrap();
    let office = Office::open(data.path(), Some(secret("correct horse"))).unwrap();
    let running = Running::start(office).await;
    let address = running.address;

    // No session: the page sends a browser to the login, the JSON says what is missing. Nothing asks
    // for HTTP Basic any more.
    let page = get(address, "/", None).await;
    assert_eq!(page.status, 303);
    assert_eq!(page.header("location").as_deref(), Some("/admin/login"));
    let json = get(address, "/admin.json", None).await;
    assert_eq!(json.status, 401);
    assert_eq!(json.header("www-authenticate"), None);
    for path in ["/admin/person?id=x", "/admin/settings"] {
        assert_eq!(get(address, path, None).await.status, 303, "{path}");
    }
    let stale = get(address, "/", Some("not-a-session")).await;
    assert_eq!(stale.status, 303);

    let login = get(address, "/admin/login", None).await;
    assert_eq!(login.status, 200);
    assert!(login.text().contains("action=\"/admin/login\""));
    assert!(login
        .header("content-security-policy")
        .unwrap()
        .contains("form-action 'self'"));

    let wrong = form(
        address,
        "/admin/login",
        None,
        &[("password", "correct horsf")],
    )
    .await;
    assert_eq!(wrong.status, 401);
    assert!(wrong.text().contains("Şifre yanlış."));
    assert_eq!(wrong.session(), None);

    let right = form(
        address,
        "/admin/login",
        None,
        &[("password", "correct horse")],
    )
    .await;
    assert_eq!(right.status, 303);
    let cookie = right.header("set-cookie").unwrap();
    assert!(
        cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"),
        "{cookie}"
    );
    let session = right.session().unwrap();
    assert_eq!(session.len(), 64);

    let page = get(address, "/", Some(&session)).await;
    assert_eq!(page.status, 200);
    assert!(page.text().contains("<title>AI Bridge Ofis</title>"));
    assert_eq!(
        get(address, "/admin.json", Some(&session)).await.status,
        200
    );
    // Someone logged in has no use for the login page.
    assert_eq!(
        get(address, "/admin/login", Some(&session)).await.status,
        303
    );

    // Logging out needs the form's token, then ends the session.
    let no_token = form(address, "/admin/logout", Some(&session), &[]).await;
    assert_eq!(no_token.status, 403);
    assert_eq!(get(address, "/", Some(&session)).await.status, 200);
    let out = form(
        address,
        "/admin/logout",
        Some(&session),
        &[("csrf", &page.csrf())],
    )
    .await;
    assert_eq!(out.status, 303);
    assert!(out.header("set-cookie").unwrap().contains("Max-Age=0"));
    assert_eq!(get(address, "/", Some(&session)).await.status, 303);

    running.stop().await;
}

#[tokio::test]
async fn wrong_passwords_make_an_address_wait() {
    let data = tempfile::tempdir().unwrap();
    let office = Office::open(data.path(), Some(secret("correct horse"))).unwrap();
    let running = Running::start(office).await;
    let address = running.address;

    for _ in 0..5 {
        let wrong = form(address, "/admin/login", None, &[("password", "guess")]).await;
        assert_eq!(wrong.status, 401);
    }
    // The right password waits too: the wait is the address's, whatever it sends.
    let held = form(
        address,
        "/admin/login",
        None,
        &[("password", "correct horse")],
    )
    .await;
    assert_eq!(held.status, 429);
    assert_eq!(held.session(), None);
    let seconds: u64 = held.header("retry-after").unwrap().parse().unwrap();
    assert!((1..=600).contains(&seconds), "{seconds}");
    assert!(held.text().contains("Çok fazla yanlış deneme."));
    assert!(get(address, "/admin/login", None)
        .await
        .text()
        .contains("Çok fazla yanlış deneme."));

    running.stop().await;
}

#[tokio::test]
async fn the_admin_intervenes_and_the_clients_meet_it() {
    let data = tempfile::tempdir().unwrap();
    let office = Office::open(data.path(), Some(secret("correct horse"))).unwrap();
    let running = Running::start(office).await;
    let address = running.address;

    // Ada's app says fifty million tokens today; only the daily ceiling of them counts.
    let ada = beat(address, "ada", "0.84.0", 50_000_000).await;
    assert_eq!(ada.status, 200, "{}", ada.text());
    let fair = &ada.json()["shop"]["fairPlay"];
    assert_eq!(fair["dailyCap"], 30_000_000);
    assert_eq!(fair["today"], 30_000_000);
    assert_eq!(ada.json()["shop"]["wallet"]["balance"], 30_000_000);
    assert_eq!(ada.json()["shop"]["admin"], Value::Null);
    assert_eq!(beat(address, "bob", "0.84.0", 1_000_000).await.status, 200);
    assert_eq!(beat(address, "cem", "0.83.0", 2_000_000).await.status, 200);

    let session = log_in(address, "correct horse").await;
    let page = get(address, "/", Some(&session)).await;
    let csrf = page.csrf();
    let admin = get(address, "/admin.json", Some(&session)).await.json();
    assert_eq!(person(&admin, "ada")["todayCounted"], 30_000_000);
    assert_eq!(person(&admin, "ada")["todayUsage"]["input"], 50_000_000);
    assert_eq!(person(&admin, "ada")["flags"], json!(["held"]));
    assert_eq!(person(&admin, "bob")["flags"], json!([]));
    assert_eq!(admin["rules"]["dailyCap"], 30_000_000);

    let act = |fields: Vec<(&'static str, &'static str)>| {
        let session = session.clone();
        let csrf = csrf.clone();
        async move {
            let mut all = vec![("csrf", csrf.as_str())];
            all.extend(fields);
            form(address, "/admin/act", Some(&session), &all).await
        }
    };

    // A form without the page's token changes nothing, whoever sends the cookie along.
    let forged = form(
        address,
        "/admin/act",
        Some(&session),
        &[("id", "bob"), ("action", "grant"), ("tokens", "999")],
    )
    .await;
    assert_eq!(forged.status, 403);
    let wrong_token = form(
        address,
        "/admin/act",
        Some(&session),
        &[
            ("csrf", "0000"),
            ("id", "bob"),
            ("action", "grant"),
            ("tokens", "999"),
        ],
    )
    .await;
    assert_eq!(wrong_token.status, 403);
    // And without a session there is nothing to send a form to.
    let no_session = form(
        address,
        "/admin/act",
        None,
        &[("id", "bob"), ("action", "grant")],
    )
    .await;
    assert_eq!(no_session.status, 303);
    assert_eq!(
        no_session.header("location").as_deref(),
        Some("/admin/login")
    );

    let granted = act(vec![
        ("id", "bob"),
        ("action", "grant"),
        ("tokens", "1.000"),
    ])
    .await;
    assert_eq!(granted.status, 303);
    let back = granted.header("location").unwrap();
    assert!(back.starts_with("/admin/person?id=bob&ok="), "{back}");
    let admin = get(address, "/admin.json", Some(&session)).await.json();
    assert_eq!(person(&admin, "bob")["balance"], 1_001_000);
    assert_eq!(person(&admin, "bob")["granted"], 1_000);
    assert_eq!(admin["log"][0]["target"], "bob");

    // What a form got wrong comes back as a notice on the person's page.
    let bad = act(vec![("id", "bob"), ("action", "grant"), ("tokens", "lots")]).await;
    assert!(bad
        .header("location")
        .unwrap()
        .starts_with("/admin/person?id=bob&err="));
    let page = get(address, &bad.header("location").unwrap(), Some(&session)).await;
    assert_eq!(page.status, 200);
    assert!(page.text().contains("bir token sayısı değil"));

    // Shut out: bob is told so and has no seat.
    assert_eq!(
        act(vec![("id", "bob"), ("action", "ban"), ("on", "1")])
            .await
            .status,
        303
    );
    let shut = beat(address, "bob", "0.84.0", 1_000_000).await;
    assert_eq!(shut.status, 403);
    assert_eq!(shut.json()["code"], "banned");
    let room = beat(address, "ada", "0.84.0", 50_000_000).await.json();
    assert!(room["people"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p["id"] != "bob"));

    // Silenced: ada's lines are refused, her seat stays.
    assert_eq!(
        act(vec![("id", "ada"), ("action", "mute"), ("on", "1")])
            .await
            .status,
        303
    );
    let line =
        json!({ "protocol": 1, "user": "ada", "install": install("ada"), "text": "merhaba" });
    let said = api(address, "/v1/chat", &line).await;
    assert_eq!(said.status, 403);
    assert_eq!(said.json()["code"], "muted");
    assert_eq!(
        act(vec![("id", "ada"), ("action", "mute"), ("on", "0")])
            .await
            .status,
        303
    );
    assert_eq!(api(address, "/v1/chat", &line).await.status, 200);

    // An admin's own things: nobody else sees or gets them.
    let buy = |user: &'static str| async move {
        api(
            address,
            "/v1/shop/buy",
            &json!({ "protocol": 1, "user": user, "install": install(user), "item": "deco.nameplate" }),
        )
        .await
    };
    let refused = buy("ada").await;
    assert_eq!(refused.status, 403);
    assert_eq!(refused.json()["code"], "adminOnly");
    let listed = |answer: &Value| {
        answer["shop"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == "deco.nameplate")
    };
    assert!(!listed(&room));
    assert_eq!(
        act(vec![("id", "ada"), ("action", "admin"), ("on", "1")])
            .await
            .status,
        303
    );
    let room = beat(address, "ada", "0.84.0", 50_000_000).await.json();
    assert_eq!(room["shop"]["admin"], true);
    assert!(listed(&room));
    let rows = room["people"].as_array().unwrap();
    assert_eq!(
        rows.iter().find(|p| p["id"] == "ada").unwrap()["admin"],
        true
    );
    assert_eq!(
        rows.iter().find(|p| p["id"] == "cem").unwrap().get("admin"),
        None
    );
    let bought = buy("ada").await;
    assert_eq!(bought.status, 200, "{}", bought.text());
    assert_eq!(
        bought.json()["shop"]["wallet"]["balance"],
        30_000_000,
        "it costs nothing"
    );
    assert_eq!(buy("cem").await.json()["code"], "adminOnly");
    // The crown is kept for an admin and dropped for anyone else.
    let look = |user: &'static str| async move {
        api(
            address,
            "/v1/look",
            &json!({ "protocol": 1, "user": user, "install": install(user), "look": { "crown": "gold", "hair": "short" } }),
        )
        .await
        .json()
    };
    assert_eq!(look("ada").await["look"]["crown"], "gold");
    assert_eq!(look("cem").await["look"].get("crown"), None);

    // The rules: a lower ceiling and an oldest app. Cem's app is older, so nothing new of his counts
    // and his shop says why.
    let rules = form(
        address,
        "/admin/rules",
        Some(&session),
        &[
            ("csrf", &csrf),
            ("dailyCap", "1.500.000"),
            ("minApp", "0.84.0"),
        ],
    )
    .await;
    assert_eq!(rules.status, 303);
    assert!(rules
        .header("location")
        .unwrap()
        .starts_with("/admin/settings?ok="));
    let cem = beat(address, "cem", "0.83.0", 9_000_000).await.json();
    assert_eq!(cem["shop"]["fairPlay"]["updateNeeded"], true);
    assert_eq!(cem["shop"]["fairPlay"]["dailyCap"], 1_500_000);
    assert_eq!(
        cem["shop"]["fairPlay"]["today"], 2_000_000,
        "what counted before stays"
    );
    assert_eq!(cem["shop"]["wallet"]["balance"], 2_000_000);
    assert_eq!(
        cem["shop"]["fairPlay"].get("countsUnattended"),
        None,
        "the app leaves out what is spent at a computer nobody is at"
    );
    let settings = get(address, "/admin/settings", Some(&session)).await;
    assert!(settings.text().contains("value=\"1.500.000\""));
    assert!(settings.text().contains("value=\"0.84.0\""));
    assert!(settings
        .text()
        .contains("name=\"countsUnattended\" value=\"1\">"));
    // The admin lets those tokens count: every app hears it in its next answer, and the form shows
    // the box ticked. Saving the form without the box takes it back.
    let rules_with = |unattended: bool| {
        let mut fields = vec![
            ("csrf", csrf.as_str()),
            ("dailyCap", "1.500.000"),
            ("minApp", "0.84.0"),
        ];
        if unattended {
            fields.push(("countsUnattended", "1"));
        }
        fields
    };
    let lets = form(address, "/admin/rules", Some(&session), &rules_with(true)).await;
    assert!(lets
        .header("location")
        .unwrap()
        .starts_with("/admin/settings?ok="));
    let cem = beat(address, "cem", "0.83.0", 9_000_000).await.json();
    assert_eq!(cem["shop"]["fairPlay"]["countsUnattended"], true);
    let settings = get(address, "/admin/settings", Some(&session)).await;
    assert!(settings
        .text()
        .contains("name=\"countsUnattended\" value=\"1\" checked>"));
    let admin = get(address, "/admin.json", Some(&session)).await.json();
    assert_eq!(admin["rules"]["countsUnattended"], true);
    form(address, "/admin/rules", Some(&session), &rules_with(false)).await;
    let cem = beat(address, "cem", "0.83.0", 9_000_000).await.json();
    assert_eq!(cem["shop"]["fairPlay"].get("countsUnattended"), None);
    let bad = form(
        address,
        "/admin/rules",
        Some(&session),
        &[("csrf", &csrf), ("dailyCap", "many"), ("minApp", "")],
    )
    .await;
    assert!(bad
        .header("location")
        .unwrap()
        .starts_with("/admin/settings?err="));

    // Counting ada again by the new ceiling takes back what the old one let through.
    assert_eq!(
        act(vec![("id", "ada"), ("action", "recount")]).await.status,
        303
    );
    let admin = get(address, "/admin.json", Some(&session)).await.json();
    assert_eq!(person(&admin, "ada")["todayCounted"], 1_500_000);
    assert_eq!(person(&admin, "ada")["balance"], 1_500_000);
    assert_eq!(person(&admin, "cem")["flags"], json!(["held", "oldApp"]));

    // A person's page, and the page of nobody.
    let page = get(address, "/admin/person?id=ada", Some(&session)).await;
    assert_eq!(page.status, 200);
    assert!(page.text().contains("yönetici"));
    assert!(page.text().contains("deco.nameplate"));
    let nobody = get(address, "/admin/person?id=nobody", Some(&session)).await;
    assert_eq!(nobody.status, 303);
    assert!(nobody.header("location").unwrap().starts_with("/?err="));

    // One computer deleted: ada keeps her page and her tokens. Someone with neither tokens nor things
    // has no page once their only computer is gone.
    let delete = |user: &'static str, install: &'static str| {
        act(vec![
            ("id", user),
            ("action", "forgetInstall"),
            ("install", install),
        ])
    };
    let to = delete("ada", "install-of-ada").await;
    let to = to.header("location").unwrap();
    assert!(to.starts_with("/admin/person?id=ada&ok="), "{to}");
    let admin = get(address, "/admin.json", Some(&session)).await.json();
    assert_eq!(person(&admin, "ada")["installs"], json!([]));
    assert_eq!(person(&admin, "ada")["balance"], 1_500_000);
    let to = delete("ada", "install-of-ada").await;
    let to = to.header("location").unwrap();
    assert!(to.starts_with("/admin/person?id=ada&err="), "{to}");
    beat(address, "eve", "0.84.0", 0).await;
    let to = delete("eve", "install-of-eve").await;
    let to = to.header("location").unwrap();
    assert!(to.starts_with("/?ok="), "{to}");

    // Forgetting bob lets him in again, as someone new.
    let forgot = act(vec![("id", "bob"), ("action", "forget")]).await;
    assert!(forgot.header("location").unwrap().starts_with("/?ok="));
    let again = beat(address, "bob", "0.84.0", 0).await;
    assert_eq!(again.status, 200);
    assert_eq!(again.json()["shop"]["wallet"]["balance"], 0);

    running.stop().await;

    // The rules, the admin, the standings and the log outlive the server.
    let saved: Value =
        serde_json::from_slice(&std::fs::read(data.path().join("office.json")).unwrap()).unwrap();
    assert_eq!(saved["rules"]["dailyCap"], 1_500_000);
    assert_eq!(saved["rules"]["minApp"], "0.84.0");
    assert_eq!(saved["rules"]["countsUnattended"], false);
    assert_eq!(saved["admins"], json!(["ada"]));
    assert!(saved["log"].as_array().unwrap().len() >= 6);
}

#[tokio::test]
async fn the_admin_sets_the_theme_and_the_visitor_and_every_client_sees_them() {
    let data = tempfile::tempdir().unwrap();
    let office = Office::open(data.path(), Some(secret("correct horse"))).unwrap();
    let running = Running::start(office).await;
    let address = running.address;

    // Out of the box: the theme follows the calendar and the visitor comes on Tuesdays and
    // Thursdays, so what a beat answers depends on today; only the shape is checked here.
    let first = beat(address, "ada", "0.84.0", 0).await.json();
    if let Some(theme) = first.get("theme") {
        assert_eq!(theme, "newyear");
    }
    if let Some(visitor) = first.get("visitor") {
        assert_eq!(visitor["name"], "Hoca");
    }

    let session = log_in(address, "correct horse").await;
    let settings = get(address, "/admin/settings", Some(&session)).await;
    assert_eq!(settings.status, 200);
    let page = settings.text();
    assert!(page.contains("action=\"/admin/scene\""));
    assert!(page.contains("name=\"theme\" value=\"auto\" checked>"));
    assert!(page.contains("name=\"visitor\" value=\"Hoca\""));
    // Gifts are on out of the box, and the presence answer says so with its list.
    assert!(page.contains("name=\"gifts\" value=\"1\" checked>"));
    assert_eq!(first["gifts"], json!([]));
    // And so is the music box.
    assert!(page.contains("name=\"music\" value=\"1\" checked>"));
    assert_eq!(first["music"]["plays"], json!([]));
    let csrf = settings.csrf();

    // Without the form's token nothing changes.
    let forged = form(
        address,
        "/admin/scene",
        Some(&session),
        &[("theme", "off"), ("from", "9"), ("until", "18")],
    )
    .await;
    assert_eq!(forged.status, 403);

    let every_day: Vec<(&str, &str)> = vec![
        ("csrf", &csrf),
        ("theme", "newyear"),
        ("visitor", "Misafir Ada"),
        ("day", "1"),
        ("day", "2"),
        ("day", "3"),
        ("day", "4"),
        ("day", "5"),
        ("day", "6"),
        ("day", "7"),
        ("from", "0"),
        ("until", "24"),
        ("gifts", "1"),
        ("music", "1"),
        ("carry", "1"),
    ];
    let saved = form(address, "/admin/scene", Some(&session), &every_day).await;
    assert_eq!(saved.status, 303, "{}", saved.text());
    assert!(saved
        .header("location")
        .unwrap()
        .starts_with("/admin/settings?ok="));

    let before = jiff::Timestamp::now().as_millisecond();
    let answer = beat(address, "ada", "0.84.0", 0).await.json();
    let after = jiff::Timestamp::now().as_millisecond();
    assert_eq!(answer["theme"], "newyear");
    let visitor = &answer["visitor"];
    assert_eq!(visitor["name"], "Misafir Ada");
    let since = visitor["since"].as_i64().unwrap();
    let until = visitor["until"].as_i64().unwrap();
    assert!(since <= before && after < until, "{visitor}");
    assert_eq!(
        visitor.as_object().unwrap().len(),
        4,
        "only name, since, until and talkMinutes: {visitor}"
    );
    assert_eq!(
        visitor["talkMinutes"], 10,
        "a form without it keeps what is set"
    );

    // A day or an hour that cannot be is refused, and the scene stays as it was.
    for bad in [
        [("from", "25"), ("until", "24"), ("day", "1")],
        [("from", "x"), ("until", "24"), ("day", "1")],
        [("from", "9"), ("until", "9"), ("day", "1")],
        [("from", "9"), ("until", "18"), ("day", "8")],
        [("from", "9"), ("until", "18"), ("theme", "spring")],
        [("from", "9"), ("until", "18"), ("talkMinutes", "241")],
        [("from", "9"), ("until", "18"), ("talkMinutes", "often")],
    ] {
        let mut fields: Vec<(&str, &str)> = vec![("csrf", &csrf), ("visitor", "Bob")];
        fields.extend(bad);
        if !fields.iter().any(|(name, _)| *name == "theme") {
            fields.push(("theme", "off"));
        }
        let refused = form(address, "/admin/scene", Some(&session), &fields).await;
        assert_eq!(refused.status, 303);
        let back = refused.header("location").unwrap();
        assert!(back.starts_with("/admin/settings?err="), "{bad:?}: {back}");
    }
    let admin = get(address, "/admin.json", Some(&session)).await.json();
    assert_eq!(
        admin["scene"],
        json!({ "theme": "newyear", "visitor": { "name": "Misafir Ada", "days": [1, 2, 3, 4, 5, 6, 7], "from": 0, "until": 24, "talkMinutes": 10 }, "gifts": true, "music": true, "carry": true })
    );
    let page = get(address, "/admin/settings", Some(&session)).await.text();
    assert!(page.contains("name=\"theme\" value=\"newyear\" checked>"));
    assert!(page.contains("name=\"visitor\" value=\"Misafir Ada\""));
    assert!(page.contains("name=\"day\" value=\"7\" checked>"));

    // How often the visitor speaks reaches every client with the next presence.
    let mut seldom = every_day.clone();
    seldom.push(("talkMinutes", "45"));
    let saved = form(address, "/admin/scene", Some(&session), &seldom).await;
    assert!(saved
        .header("location")
        .unwrap()
        .starts_with("/admin/settings?ok="));
    let answer = beat(address, "ada", "0.84.0", 0).await.json();
    assert_eq!(answer["visitor"]["talkMinutes"], 45);
    let page = get(address, "/admin/settings", Some(&session)).await.text();
    assert!(page.contains("name=\"talkMinutes\" min=\"0\" max=\"240\" value=\"45\""));

    // Off, with nobody to visit and the gifts box left unticked: none of them is in the answer.
    let quiet = form(
        address,
        "/admin/scene",
        Some(&session),
        &[
            ("csrf", &csrf),
            ("theme", "off"),
            ("visitor", ""),
            ("from", "9"),
            ("until", "18"),
        ],
    )
    .await;
    assert!(quiet
        .header("location")
        .unwrap()
        .starts_with("/admin/settings?ok="));
    let answer = beat(address, "ada", "0.84.0", 0).await.json();
    assert!(answer.get("theme").is_none(), "{answer}");
    assert!(answer.get("visitor").is_none(), "{answer}");
    assert!(answer.get("gifts").is_none(), "{answer}");
    assert!(answer.get("music").is_none(), "{answer}");
    assert_eq!(
        answer["roam"]["carry"], false,
        "only who bought a thing moves it"
    );
    let page = get(address, "/admin/settings", Some(&session)).await.text();
    assert!(page.contains("name=\"gifts\" value=\"1\">"));
    let admin = get(address, "/admin.json", Some(&session)).await.json();
    assert_eq!(admin["scene"]["gifts"], false);

    running.stop().await;
    let saved: Value =
        serde_json::from_slice(&std::fs::read(data.path().join("office.json")).unwrap()).unwrap();
    assert_eq!(
        saved["scene"],
        json!({ "theme": "off", "visitor": { "name": "", "days": [], "from": 9, "until": 18, "talkMinutes": 45 }, "gifts": false, "music": false, "carry": false })
    );
}

#[tokio::test]
async fn the_admin_chooses_who_gets_a_share_of_the_foosball_coins() {
    let data = tempfile::tempdir().unwrap();
    let office = Office::open(data.path(), Some(secret("correct horse"))).unwrap();
    let running = Running::start(office).await;
    let address = running.address;
    let locked = get(address, "/admin/foosball", None).await;
    assert_eq!(locked.status, 303, "behind the login");
    let first = beat(address, "ada", "0.93.0", 0).await.json();
    assert!(
        first["foosball"].get("keeper").is_none(),
        "nobody at the start"
    );
    let session = log_in(address, "correct horse").await;
    let page = get(address, "/admin/foosball", Some(&session)).await;
    let csrf = page.csrf();
    let text = page.text();
    assert!(text.contains("name=\"share\" min=\"0\" max=\"100\" value=\"25\""));
    assert!(text.contains("<option value=\"ada\">"));

    let save = |keeper: &'static str, share: &'static str| {
        [
            ("csrf", csrf.clone()),
            ("on", "1".to_owned()),
            ("keeper", keeper.to_owned()),
            ("share", share.to_owned()),
        ]
    };
    let forged = form(
        address,
        "/admin/foosball",
        Some(&session),
        &[("on", "1"), ("keeper", "ada"), ("share", "25")],
    )
    .await;
    assert_eq!(forged.status, 403);
    for (keeper, share) in [("nobody", "25"), ("ada", "101"), ("ada", "çok")] {
        let fields = save(keeper, share);
        let fields: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let refused = form(address, "/admin/foosball", Some(&session), &fields).await;
        let back = refused.header("location").unwrap();
        assert!(back.contains("err="), "{keeper} {share}: {back}");
    }
    let fields = save("ada", "25");
    let fields: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let saved = form(address, "/admin/foosball", Some(&session), &fields).await;
    let back = saved.header("location").unwrap();
    assert!(back.contains("ok="), "{back}");
    let told = beat(address, "ada", "0.93.0", 0).await.json();
    assert_eq!(
        (&told["foosball"]["keeper"], &told["foosball"]["share"]),
        (&json!("ada"), &json!(25))
    );
    let page = get(address, "/admin/foosball", Some(&session)).await.text();
    assert!(page.contains("<option value=\"ada\" selected>"));

    // A box that was not ticked closes the table, and the app is told of none.
    let closed: Vec<(&str, &str)> = fields.into_iter().filter(|(k, _)| *k != "on").collect();
    form(address, "/admin/foosball", Some(&session), &closed).await;
    let told = beat(address, "ada", "0.93.0", 0).await.json();
    assert!(told.get("foosball").is_none(), "{told}");
}

#[tokio::test]
async fn the_admin_keeps_the_music_boxs_songs() {
    let data = tempfile::tempdir().unwrap();
    let office = Office::open(data.path(), Some(secret("correct horse"))).unwrap();
    let running = Running::start(office).await;
    let address = running.address;
    let locked = get(address, "/admin/music", None).await;
    assert_eq!(locked.status, 303, "behind the login");
    let session = log_in(address, "correct horse").await;
    let page = get(address, "/admin/music", Some(&session)).await;
    let csrf = page.csrf();
    assert!(!page.text().contains("/admin/music/reset"));

    let song = [
        ("link", "https://youtu.be/newSong_-01?si=x"),
        ("title", "Yeni <şarkı>"),
        ("artist", "Ada"),
        ("length", "3:33"),
    ];
    let forged = form(address, "/admin/music/song", Some(&session), &song).await;
    assert_eq!(forged.status, 403);
    let save = |length: &'static str| {
        let mut fields: Vec<(&str, &str)> = vec![("csrf", &csrf)];
        fields.extend(song);
        fields[4].1 = length;
        fields
    };

    // Refused, what was typed is back in the form.
    let refused = form(address, "/admin/music/song", Some(&session), &save("333")).await;
    let back = refused.header("location").unwrap();
    assert!(back.contains("&err="), "{back}");
    let page = get(address, &back, Some(&session)).await.text();
    assert!(page.contains("name=\"title\" value=\"Yeni &lt;şarkı&gt;\""));
    assert!(page.contains("name=\"length\" value=\"333\""));

    let songs = |answer: &Value| answer["music"]["songs"].as_array().unwrap().clone();
    let before = songs(&beat(address, "ada", "0.84.0", 0).await.json());
    let saved = form(address, "/admin/music/song", Some(&session), &save("3:33")).await;
    let back = saved.header("location").unwrap();
    assert!(back.starts_with("/admin/music?ok="), "{back}");
    let after = songs(&beat(address, "ada", "0.84.0", 0).await.json());
    assert_eq!(after.len(), before.len() + 1, "in every app's list");
    let added = after.last().unwrap();
    assert_eq!(added["video"], "newSong_-01");
    assert_eq!(added["seconds"], 213);

    let id = added["id"].as_str().unwrap().to_owned();
    let remove = [("csrf", csrf.as_str()), ("song", id.as_str())];
    let removed = form(address, "/admin/music/remove", Some(&session), &remove).await;
    assert!(removed.header("location").unwrap().contains("?ok="));
    let again = form(address, "/admin/music/remove", Some(&session), &remove).await;
    assert!(again.header("location").unwrap().contains("?err="));
    let first = before[0]["id"].as_str().unwrap();
    let remove = [("csrf", csrf.as_str()), ("song", first)];
    form(address, "/admin/music/remove", Some(&session), &remove).await;
    let left = songs(&beat(address, "ada", "0.84.0", 0).await.json());
    assert_eq!(left, before[1..]);

    let page = get(address, "/admin/music", Some(&session)).await.text();
    assert!(page.contains("/admin/music/reset"));
    let token = [("csrf", csrf.as_str())];
    form(address, "/admin/music/reset", Some(&session), &token).await;
    let answer = beat(address, "ada", "0.84.0", 0).await.json();
    assert_eq!(songs(&answer), before);
    running.stop().await;
}

#[tokio::test]
async fn the_admin_runs_a_campaign_and_every_shop_shows_it() {
    let data = tempfile::tempdir().unwrap();
    let office = Office::open(data.path(), Some(secret("correct horse"))).unwrap();
    let running = Running::start(office).await;
    let address = running.address;
    assert_eq!(get(address, "/admin/campaigns", None).await.status, 303);
    let session = log_in(address, "correct horse").await;
    let page = get(address, "/admin/campaigns", Some(&session)).await;
    let csrf = page.csrf();
    assert!(page.text().contains("Henüz kampanya yok"));
    let template = get(address, "/admin/campaigns?template=newyear", Some(&session))
        .await
        .text();
    assert!(template.contains("value=\"Yılbaşı kampanyası\""));
    assert!(template.contains("value=\"deco.snowglobe\" selected"));

    let item = |answer: &Value, id: &str| {
        let items = answer["shop"]["items"].as_array().unwrap();
        items.iter().find(|item| item["id"] == id).unwrap().clone()
    };
    let before = beat(address, "ada", "0.92.0", 20_000_000).await.json();
    assert!(before["shop"].get("campaigns").is_none());
    let list = item(&before, "deco.duck")["price"].as_u64().unwrap();

    let mut offer = vec![
        ("name", "Açılış <indirimi>"),
        ("on", "1"),
        ("when", "always"),
        ("percent", "50"),
        ("group", "desk"),
        ("free0", "deco.snowglobe"),
        ("at0", "1.000.000"),
    ];
    let forged = form(address, "/admin/campaigns", Some(&session), &offer).await;
    assert_eq!(forged.status, 403);
    offer.push(("csrf", csrf.as_str()));
    // Refused, what was typed is still in the form.
    offer[3].1 = "95";
    let refused = form(address, "/admin/campaigns", Some(&session), &offer).await;
    assert_eq!(refused.status, 400);
    assert!(refused.text().contains("value=\"Açılış &lt;indirimi&gt;\""));
    offer[3].1 = "50";
    let saved = form(address, "/admin/campaigns", Some(&session), &offer).await;
    assert_eq!(saved.status, 303, "{}", saved.text());

    let after = beat(address, "ada", "0.92.0", 20_000_000).await.json();
    assert_eq!(item(&after, "deco.duck")["price"], list / 2);
    assert_eq!(item(&after, "deco.duck")["was"], list);
    assert!(item(&after, "hat.cap").get("was").is_none());
    let campaign = &after["shop"]["campaigns"][0];
    assert_eq!(campaign["name"], "Açılış <indirimi>");
    assert_eq!(campaign["freebies"][0]["got"], false);

    let bought = api(
        address,
        "/v1/shop/buy",
        &json!({ "protocol": 1, "user": "ada", "install": install("ada"), "item": "deco.duck" }),
    )
    .await
    .json();
    assert_eq!(bought["shop"]["wallet"]["spent"], list / 2);
    assert_eq!(bought["shop"]["campaigns"][0]["freebies"][0]["got"], true);
    let owned = bought["shop"]["owned"].as_array().unwrap();
    assert!(owned.contains(&json!("deco.snowglobe")));

    let page = get(address, "/admin/campaigns", Some(&session))
        .await
        .text();
    assert!(page.contains("Açılış &lt;indirimi&gt;") && !page.contains("Açılış <indirimi>"));
    assert!(page.contains("sürüyor") && page.contains("Kar küresi: 1 kişiye verildi"));
    let edit = get(address, "/admin/campaigns?edit=1", Some(&session)).await;
    assert!(edit.text().contains("name=\"id\" value=\"1\""));

    let switch = [("csrf", csrf.as_str()), ("id", "1"), ("on", "0")];
    form(address, "/admin/campaigns/switch", Some(&session), &switch).await;
    let closed = beat(address, "ada", "0.92.0", 20_000_000).await.json();
    assert_eq!(item(&closed, "deco.duck")["price"], list);
    assert!(closed["shop"].get("campaigns").is_none());
    let remove = [("csrf", csrf.as_str()), ("id", "1")];
    let gone = form(address, "/admin/campaigns/remove", Some(&session), &remove).await;
    assert!(gone.header("location").unwrap().contains("?ok="));
    let gone = form(address, "/admin/campaigns/remove", Some(&session), &remove).await;
    assert!(gone.header("location").unwrap().contains("?err="));
    running.stop().await;
}

#[tokio::test]
async fn the_admin_melts_the_snowmen_from_the_settings_page() {
    let data = tempfile::tempdir().unwrap();
    let office = Office::open(data.path(), Some(secret("correct horse"))).unwrap();
    let running = Running::start(office).await;
    let address = running.address;
    let session = log_in(address, "correct horse").await;
    let csrf = get(address, "/admin/settings", Some(&session)).await.csrf();
    let dressed = form(
        address,
        "/admin/scene",
        Some(&session),
        &[
            ("csrf", &csrf),
            ("theme", "newyear"),
            ("visitor", ""),
            ("from", "9"),
            ("until", "18"),
            ("gifts", "1"),
        ],
    )
    .await;
    assert_eq!(dressed.status, 303);

    beat(address, "ada", "0.84.0", 0).await;
    for x in ["1", "2"] {
        let rolled = api(
            address,
            "/v1/snowman",
            &json!({ "protocol": 1, "user": "ada", "install": install("ada"), "action": "roll", "x": x.parse::<f64>().unwrap(), "z": 1, "r": 0.2 }),
        )
        .await;
        assert_eq!(rolled.status, 200, "{}", rolled.text());
    }
    let page = get(address, "/admin/settings", Some(&session)).await.text();
    assert!(
        page.contains("Şu an ofiste <b>2</b> kardan adam var."),
        "{page}"
    );
    assert!(page.contains("action=\"/admin/snow/clear\""));

    // Without the form's token nothing melts; with it, everything does at once.
    let forged = form(address, "/admin/snow/clear", Some(&session), &[]).await;
    assert_eq!(forged.status, 403);
    assert_eq!(
        get(address, "/admin/snow/clear", Some(&session))
            .await
            .status,
        405
    );
    let melted = form(
        address,
        "/admin/snow/clear",
        Some(&session),
        &[("csrf", &csrf)],
    )
    .await;
    assert_eq!(melted.status, 303, "{}", melted.text());
    assert!(melted
        .header("location")
        .unwrap()
        .starts_with("/admin/settings?ok="));
    let answer = beat(address, "ada", "0.84.0", 0).await.json();
    assert_eq!(answer["snowmen"], json!([]));
    let page = get(address, "/admin/settings", Some(&session)).await.text();
    assert!(page.contains("Şu an ofiste <b>0</b> kardan adam var."));
    let admin = get(address, "/admin.json", Some(&session)).await.json();
    assert_eq!(admin["log"][0]["what"], "Kardan adamlar eritildi: 2.");
    running.stop().await;
}

#[tokio::test]
async fn the_password_rests_only_as_a_salted_hash_and_can_be_changed() {
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("admin-password");
    std::fs::write(&file, "correct horse\n").unwrap();
    let secret = AdminPassword::File(file.clone())
        .resolve_with(ROUNDS)
        .unwrap()
        .unwrap();
    assert_eq!(secret.replaced, Some(Ok(())));
    let kept = std::fs::read_to_string(&file).unwrap();
    assert!(kept.starts_with("$pbkdf2-sha256$i=1000$"), "{kept}");
    assert!(!kept.contains("correct horse"));

    let office = Office::open(data.path(), Some(secret))
        .unwrap()
        .with_password_rounds(ROUNDS);
    let running = Running::start(office).await;
    let address = running.address;
    let session = log_in(address, "correct horse").await;
    let settings = get(address, "/admin/settings", Some(&session)).await;
    assert!(settings.text().contains("action=\"/admin/password\""));
    let csrf = settings.csrf();
    let change = |current: &'static str, new: &'static str, again: &'static str| {
        let (session, csrf) = (session.clone(), csrf.clone());
        async move {
            form(
                address,
                "/admin/password",
                Some(&session),
                &[
                    ("csrf", &csrf),
                    ("current", current),
                    ("new", new),
                    ("again", again),
                ],
            )
            .await
        }
    };

    for (current, new, again) in [
        ("wrong horse", "battery staple", "battery staple"),
        ("correct horse", "battery staple", "battery stable"),
        ("correct horse", "short", "short"),
    ] {
        let refused = change(current, new, again).await;
        assert_eq!(refused.status, 303);
        let back = refused.header("location").unwrap();
        assert!(back.starts_with("/admin/settings?err="), "{back}");
        assert_eq!(refused.session(), None);
    }
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        kept,
        "nothing changed yet"
    );

    let changed = change("correct horse", "battery staple", "battery staple").await;
    assert_eq!(changed.status, 303);
    assert!(changed
        .header("location")
        .unwrap()
        .starts_with("/admin/settings?ok="));
    let fresh = changed.session().expect("this browser stays in");
    assert_ne!(fresh, session);
    // Every session from before ended; the new one works.
    assert_eq!(get(address, "/", Some(&session)).await.status, 303);
    assert_eq!(get(address, "/", Some(&fresh)).await.status, 200);

    let now = std::fs::read_to_string(&file).unwrap();
    assert_ne!(now, kept);
    assert!(!now.contains("battery staple"));
    let hash = PasswordHash::parse(&now).expect("a hash line");
    assert!(hash.verify(b"battery staple"));
    assert!(!hash.verify(b"correct horse"));

    let old = form(
        address,
        "/admin/login",
        None,
        &[("password", "correct horse")],
    )
    .await;
    assert_eq!(old.status, 401);
    log_in(address, "battery staple").await;
    running.stop().await;

    // The next start reads the hash and takes the new password.
    let again = AdminPassword::File(file)
        .resolve_with(ROUNDS)
        .unwrap()
        .unwrap();
    assert_eq!(again.replaced, None, "a hash is left as it is");
    assert!(again.hash.verify(b"battery staple"));
}

#[tokio::test]
async fn without_a_password_the_pages_open_only_to_this_machine_under_its_own_name() {
    let data = tempfile::tempdir().unwrap();
    let running = Running::start(Office::open(data.path(), None).unwrap()).await;
    let address = running.address;
    assert_eq!(beat(address, "ada", "0.84.0", 10).await.status, 200);

    let page = get(address, "/", None).await;
    assert_eq!(page.status, 200);
    assert!(
        !page.text().contains("/admin/logout"),
        "there is no session to end"
    );
    // Nothing to log in with.
    assert_eq!(get(address, "/admin/login", None).await.status, 303);
    let settings = get(address, "/admin/settings", None).await;
    assert!(!settings.text().contains("action=\"/admin/password\""));

    // Forms work with the page's token, and only with it.
    let person = get(address, "/admin/person?id=ada", None).await;
    let csrf = person.csrf();
    let fields = [
        ("csrf", csrf.as_str()),
        ("id", "ada"),
        ("action", "grant"),
        ("tokens", "500"),
    ];
    assert_eq!(form(address, "/admin/act", None, &fields).await.status, 303);
    assert_eq!(
        form(address, "/admin/act", None, &fields[1..]).await.status,
        403
    );
    let admin = get(address, "/admin.json", None).await.json();
    assert_eq!(admin["people"][0]["balance"], 510);

    // Another site's name that was pointed at this machine reads nothing and changes nothing.
    let rebound = send(address, "GET", "/", "evil.example.com:7420", None, "", b"").await;
    assert_eq!(rebound.status, 403);
    let body = format!("csrf={csrf}&id=ada&action=grant&tokens=500");
    let rebound = send(
        address,
        "POST",
        "/admin/act",
        "evil.example.com:7420",
        None,
        "application/x-www-form-urlencoded",
        body.as_bytes(),
    )
    .await;
    assert_eq!(rebound.status, 403);
    // The room's own protocol does not care what the server is called.
    let health = send(
        address,
        "GET",
        "/v1/health",
        "office.example.com",
        None,
        "",
        b"",
    )
    .await;
    assert_eq!(health.status, 200);

    running.stop().await;
}

/// What people write on a whiteboard: read by everyone, refused by the rules, hidden when reported, and
/// settled on the admin's page.
#[tokio::test]
async fn the_admin_sees_who_wrote_what_on_the_whiteboard_and_settles_it() {
    use ai_bridge_office_server::catalog::Catalog;

    let data = tempfile::tempdir().unwrap();
    let office = Office::open(data.path(), Some(secret("correct horse")))
        .unwrap()
        .with_catalog(Catalog::built_in(1));
    let running = Running::start(office).await;
    let address = running.address;
    assert_eq!(get(address, "/admin/board", None).await.status, 303);
    for user in ["ada", "bora", "cem"] {
        let seen = beat(address, user, "0.96.0", 5_000_000).await.json();
        assert_eq!(seen["board"]["notes"], json!([]));
        assert_eq!(seen["board"]["maxChars"], 80);
    }
    let bought = api(
        address,
        "/v1/room/buy",
        &json!({
            "protocol": 1, "user": "ada", "install": install("ada"),
            "item": "furniture.whiteboard", "place": { "x": 1, "z": 1, "turn": 0 },
        }),
    )
    .await
    .json();
    let board = bought["bought"].as_u64().unwrap();
    let asks = |user: &str, fields: Value| {
        let mut body = json!({ "protocol": 1, "user": user, "install": install(user) });
        for (key, value) in fields.as_object().unwrap() {
            body[key] = value.clone();
        }
        body
    };
    let write = |text: &str| json!({ "action": "write", "board": board, "text": text });
    let foul = api(address, "/v1/board", &asks("bora", write("s.i.k.t.i.r"))).await;
    assert_eq!(
        (foul.status, foul.json()["code"].clone()),
        (409, json!("badWords"))
    );
    let wrote = api(
        address,
        "/v1/board",
        &asks("bora", write("<b>Sunum</b> 3'te")),
    )
    .await;
    assert_eq!(wrote.status, 200, "{}", wrote.text());
    let note = wrote.json()["board"]["notes"][0].clone();
    assert_eq!(note["text"], "<b>Sunum</b> 3'te");
    assert_eq!(note["pen"], "black");
    assert_eq!(note["erasable"], true);
    let fast = api(address, "/v1/board", &asks("bora", write("bir daha"))).await;
    assert_eq!(
        (fast.status, fast.json()["code"].clone()),
        (429, json!("tooFast"))
    );
    let seen = beat(address, "cem", "0.96.0", 0).await.json();
    assert_eq!(seen["board"]["notes"][0]["name"], "bora");
    assert!(seen["board"]["notes"][0].get("erasable").is_none());

    // Two people report it: nobody sees it, the admin does, with who wrote it.
    let id = note["id"].as_u64().unwrap();
    for user in ["cem", "ada"] {
        let told = api(
            address,
            "/v1/board",
            &asks(user, json!({ "action": "report", "id": id })),
        )
        .await;
        assert_eq!(told.status, 200);
        assert_eq!(told.json()["board"]["notes"], json!([]));
    }
    let seen = beat(address, "bora", "0.96.0", 0).await.json();
    assert_eq!(seen["board"]["notes"], json!([]));
    let session = log_in(address, "correct horse").await;
    let page = get(address, "/admin/board", Some(&session)).await;
    let csrf = page.csrf();
    let text = page.text();
    assert!(text.contains("&lt;b&gt;Sunum&lt;/b&gt;"), "{text}");
    assert!(text.contains("bora (bora)"));
    assert!(text.contains("ada, cem <b>(gizli)</b>"));

    let id = id.to_string();
    let forged = [("do", "keep"), ("id", id.as_str())];
    let forged = form(address, "/admin/board", Some(&session), &forged).await;
    assert_eq!(forged.status, 403);
    let settle = |what: &'static str| {
        [
            ("csrf", csrf.clone()),
            ("do", what.into()),
            ("id", id.clone()),
        ]
    };
    for (what, left) in [("keep", 1), ("remove", 0)] {
        let fields = settle(what);
        let fields: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let done = form(address, "/admin/board", Some(&session), &fields).await;
        assert_eq!(done.status, 303, "{}", done.text());
        assert!(done
            .header("location")
            .unwrap()
            .starts_with("/admin/board?ok="));
        let seen = beat(address, "cem", "0.96.0", 0).await.json();
        assert_eq!(seen["board"]["notes"].as_array().unwrap().len(), left);
    }

    // A box that is not ticked turns writing off, and the notes are told to nobody.
    let fields = [
        ("csrf", csrf.as_str()),
        ("do", "rules"),
        ("words", "maaş%0D%0Azam*"),
    ];
    let off = form(address, "/admin/board", Some(&session), &fields).await;
    assert_eq!(off.status, 303);
    assert!(beat(address, "cem", "0.96.0", 0)
        .await
        .json()
        .get("board")
        .is_none());
    let page = get(address, "/admin/board", Some(&session)).await.text();
    assert!(page.contains("maaş\nzam*</textarea>"), "{page}");
    assert!(page.contains("Tahtada not yok."));
    let refused = api(address, "/v1/board", &asks("cem", write("merhaba"))).await;
    assert_eq!(
        (refused.status, refused.json()["code"].clone()),
        (403, json!("boardOff"))
    );
    running.stop().await;
}

/// The organization's settings: uploaded once as the files of an organization build, taken by every
/// app the office knows, kept over a restart, and gone everywhere once the admin forgets them.
#[tokio::test]
async fn the_admin_uploads_the_organizations_settings_and_the_apps_take_them() {
    let folder = tempfile::tempdir().unwrap();
    let open = || Office::open(folder.path(), Some(secret("a long password"))).unwrap();
    let running = Running::start(open()).await;
    let address = running.address;
    let path = "/admin/organization";

    let who = json!({ "protocol": 1, "user": "ayse", "install": install("ayse") });
    // Nobody the office does not know, and nobody without the password.
    let stranger = api(address, "/v1/organization", &who).await;
    assert_eq!(stranger.status, 403, "{}", stranger.text());
    assert_eq!(get(address, path, None).await.status, 303);
    let first = beat(address, "ayse", "0.106.0", 0).await.json();
    assert_eq!(first["organization"], "");

    let session = log_in(address, "a long password").await;
    let page = get(address, path, Some(&session)).await;
    assert_eq!(page.status, 200);
    let upload = |csrf: &str| {
        let agent = "---\ndescription: Knows Acme's code.\n---\nRead <first>.\n";
        format!(
            "--XyZ\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{csrf}\r\n\
             --XyZ\r\nContent-Disposition: form-data; name=\"do\"\r\n\r\nupload\r\n\
             --XyZ\r\nContent-Disposition: form-data; name=\"files\"; filename=\"organization.env\"\r\n\r\n\
             AI_BRIDGE_ORG_JIRA_URL=https://jira.example.com\nAI_BRIDGE_ORG_MODEL=Acme-Large\n\r\n\
             --XyZ\r\nContent-Disposition: form-data; name=\"files\"; filename=\"acme-expert.md\"\r\n\r\n\
             {agent}\r\n--XyZ--\r\n"
        )
    };
    let post = |csrf: String| {
        let session = session.clone();
        async move {
            let kind = "multipart/form-data; boundary=XyZ";
            let host = address.to_string();
            let body = upload(&csrf);
            send(
                address,
                "POST",
                path,
                &host,
                Some(&session),
                kind,
                body.as_bytes(),
            )
            .await
        }
    };
    assert_eq!(post("forged".into()).await.status, 403);
    let done = post(page.csrf()).await;
    assert_eq!(done.status, 303);
    assert!(done
        .header("location")
        .unwrap()
        .starts_with("/admin/organization?ok="));

    let version = beat(address, "ayse", "0.106.0", 0).await.json()["organization"].clone();
    assert_eq!(version.as_str().unwrap().len(), 32);
    let taken = api(address, "/v1/organization", &who).await.json();
    assert_eq!(taken["version"], version);
    assert_eq!(taken["organization"]["jiraUrl"], "https://jira.example.com");
    assert_eq!(taken["organization"]["agents"][0]["name"], "acme-expert");
    let shown = get(address, path, Some(&session)).await.text();
    assert!(shown.contains("value=\"Acme-Large\"") && shown.contains("Read &lt;first&gt;."));

    // By hand: a wrong address changes nothing, a right one gives a new version and keeps the agent.
    let save = |jira: &'static str| {
        let fields = [
            ("csrf", page.csrf()),
            ("do", "save".into()),
            ("JIRA_URL", jira.into()),
        ];
        let session = session.clone();
        async move {
            let fields: Vec<(&str, &str)> = fields
                .iter()
                .map(|(name, text)| (*name, text.as_str()))
                .collect();
            form(address, path, Some(&session), &fields).await
        }
    };
    let wrong = save("jira.example.com").await;
    assert!(wrong.header("location").unwrap().contains("?err="));
    save("https://jira2.example.com").await;
    let later = api(address, "/v1/organization", &who).await.json();
    assert_ne!(later["version"], version);
    assert_eq!(
        later["organization"]["jiraUrl"],
        "https://jira2.example.com"
    );
    assert_eq!(later["organization"]["model"], "");
    assert_eq!(later["organization"]["agents"][0]["name"], "acme-expert");

    running.stop().await;
    let running = Running::start(open()).await;
    let address = running.address;
    let after = beat(address, "ayse", "0.106.0", 0).await.json();
    assert_eq!(after["organization"], later["version"]);
    let session = log_in(address, "a long password").await;
    let csrf = get(address, path, Some(&session)).await.csrf();
    let gone = [("csrf", csrf.as_str()), ("do", "wipe")];
    assert_eq!(form(address, path, Some(&session), &gone).await.status, 303);
    let none = beat(address, "ayse", "0.106.0", 0).await.json();
    assert_eq!(none["organization"], "");
    running.stop().await;
}
