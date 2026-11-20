//! A provider profile that signs in, over a loopback issuer and gateway.
use super::*;
use crate::credential_store::{CredentialStoreKind, FakeCredentialStore};
use crate::native::provider_oauth;
use std::collections::VecDeque;
use url::Url;

/// One server for both: `/token` answers as the test's issuer does, `/chat/completions` accepts the
/// tokens in `valid` and records every token it sees.
#[derive(Default)]
struct Issuer {
    /// What `/token` answers next for a refresh. Empty means a new token is issued.
    answers: VecDeque<(u16, String)>,
    /// The refresh token the issuer will accept. Using any other is refused, as a rotating issuer does.
    refresh: String,
    issued: usize,
    /// Seconds the tokens it issues last.
    lifetime: u64,
    valid: Vec<String>,
    /// The gateway refuses every token, however new.
    refuses: bool,
    seen: Vec<String>,
    forms: Vec<String>,
    device_polls: usize,
}

fn form_field(form: &str, name: &str) -> Option<String> {
    url::form_urlencoded::parse(form.as_bytes())
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

async fn respond(socket: &mut TcpStream, status: u16, content_type: &str, body: &str) {
    let _ = socket
        .write_all(
            format!(
                "HTTP/1.1 {status} X\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await;
}

async fn serve(issuer: Arc<Mutex<Issuer>>) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let issuer = issuer.clone();
            tokio::spawn(async move {
                let mut bytes = Vec::new();
                let mut buffer = [0; 8192];
                let end = loop {
                    let n = socket.read(&mut buffer).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    bytes.extend_from_slice(&buffer[..n]);
                    if let Some(i) = bytes.windows(4).position(|b| b == b"\r\n\r\n") {
                        break i + 4;
                    }
                };
                let head = String::from_utf8_lossy(&bytes[..end]).into_owned();
                let length = head
                    .lines()
                    .find_map(|line| {
                        line.split_once(':')
                            .filter(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                            .and_then(|(_, v)| v.trim().parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                while bytes.len() < end + length {
                    let n = socket.read(&mut buffer).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    bytes.extend_from_slice(&buffer[..n]);
                }
                let form = String::from_utf8_lossy(&bytes[end..]).into_owned();
                let path = head.split_whitespace().nth(1).unwrap_or("").to_owned();
                let token = head
                    .lines()
                    .find_map(|line| {
                        line.split_once(':')
                            .filter(|(k, _)| k.eq_ignore_ascii_case("authorization"))
                            .map(|(_, v)| v.trim().trim_start_matches("Bearer ").to_owned())
                    })
                    .unwrap_or_default();
                if path.ends_with("/chat/completions") {
                    let accepted = {
                        let mut issuer = issuer.lock().unwrap();
                        issuer.seen.push(token.clone());
                        !issuer.refuses && issuer.valid.contains(&token)
                    };
                    if accepted {
                        let frames = [
                            json!({"choices":[{"index":0,"delta":{"content":"answered"},"finish_reason":"stop"}]}).to_string(),
                            "[DONE]".to_owned(),
                        ];
                        let body: String = frames
                            .iter()
                            .map(|frame| format!("data: {frame}\n\n"))
                            .collect();
                        respond(&mut socket, 200, "text/event-stream", &body).await;
                    } else {
                        respond(
                            &mut socket,
                            401,
                            "application/json",
                            r#"{"error":{"message":"bad token"}}"#,
                        )
                        .await;
                    }
                    return;
                }
                if path.ends_with("/device") {
                    let body = json!({"device_code":"device-1","user_code":"ABCD-EFGH","verification_uri":"https://issuer.invalid/activate","expires_in":60,"interval":1});
                    respond(&mut socket, 200, "application/json", &body.to_string()).await;
                    return;
                }
                let answer = {
                    let mut issuer = issuer.lock().unwrap();
                    issuer.forms.push(form.clone());
                    let grant = form_field(&form, "grant_type").unwrap_or_default();
                    if grant.ends_with("device_code") {
                        issuer.device_polls += 1;
                        if issuer.device_polls < 2 {
                            (400, json!({"error":"authorization_pending"}).to_string())
                        } else {
                            issuer.issue()
                        }
                    } else if grant == "refresh_token" {
                        if let Some(scripted) = issuer.answers.pop_front() {
                            scripted
                        } else if form_field(&form, "refresh_token").as_deref()
                            != Some(issuer.refresh.as_str())
                        {
                            (400, json!({"error":"invalid_grant"}).to_string())
                        } else {
                            issuer.issue()
                        }
                    } else {
                        issuer.issue()
                    }
                };
                respond(&mut socket, answer.0, "application/json", &answer.1).await;
            });
        }
    });
    (base, task)
}

impl Issuer {
    fn issue(&mut self) -> (u16, String) {
        self.issued += 1;
        let access = format!("issued-access-{}", self.issued);
        self.refresh = format!("issued-refresh-{}", self.issued);
        self.valid.push(access.clone());
        (
            200,
            json!({"access_token":access,"token_type":"Bearer","expires_in":self.lifetime,"refresh_token":self.refresh}).to_string(),
        )
    }
}

struct Signed {
    rig: TestRig,
    issuer: Arc<Mutex<Issuer>>,
    base: String,
    cwd: String,
    session: String,
    _server: tokio::task::JoinHandle<()>,
}

async fn signed(name: &str) -> Signed {
    let rig = TestRig::new();
    let cwd = rig.project_dir(name);
    let issuer = Arc::new(Mutex::new(Issuer {
        lifetime: 3600,
        ..Issuer::default()
    }));
    let (base, server) = serve(issuer.clone()).await;
    rig.set_cli_path("definitely-absent-native-test-agent.exe");
    rig.services
        .native
        .config
        .update(&json!({
            "endpoint": format!("{base}/chat/completions"),
            "model": "m",
            "credentialSource": "oauth",
            "embeddingModel": null,
            "oauth": {
                "authorizationUrl": format!("{base}/authorize"),
                "tokenUrl": format!("{base}/token"),
                "deviceAuthorizationUrl": format!("{base}/device"),
                "clientId": "the-users-client",
                "scopes": "chat offline",
            },
        }))
        .unwrap();
    rig.services.connections.add("native-window");
    rig.services
        .sessions
        .subscribe("native-window", name, Some(&cwd));
    Signed {
        rig,
        issuer,
        base,
        cwd,
        session: name.to_owned(),
        _server: server,
    }
}

impl Signed {
    fn native(&self) -> Arc<NativeRuntime> {
        self.rig.services.native.clone()
    }
    /// A login as if the flow had run: this access token, valid for `seconds` (negative: past).
    fn login(&self, access: &str, seconds: i64, refresh: Option<&str>) {
        let profile = self.native().config.load().unwrap();
        let oauth = profile.oauth.as_ref().expect("a signed-in profile");
        oauth.store_for_test(&format!("{}/token", self.base), access, seconds, refresh);
        self.issuer.lock().unwrap().valid.push(access.to_owned());
        if let Some(refresh) = refresh {
            self.issuer.lock().unwrap().refresh = refresh.to_owned();
        }
    }
    fn records(&self) -> Vec<Value> {
        self.native().store.read(&self.cwd, &self.session).unwrap()
    }
    async fn ask(&self) -> Result<(), String> {
        tokio::time::timeout(
            Duration::from_secs(60),
            self.native()
                .execute(turn(&self.session, &self.cwd, "hello"), "sign-in"),
        )
        .await
        .expect("the turn ends")
    }
    fn secrets_are_nowhere(&self) {
        let journal = self
            .records()
            .iter()
            .map(Value::to_string)
            .collect::<String>();
        let view = self.native().config.get().unwrap().to_string();
        for text in [journal, view] {
            assert!(!text.contains("issued-access"), "{text}");
            assert!(!text.contains("issued-refresh"), "{text}");
            assert!(!text.contains("first-access"), "{text}");
            assert!(!text.contains("first-refresh"), "{text}");
        }
    }
}

#[tokio::test]
async fn a_chat_outlives_its_tokens_with_no_failed_turn_on_an_issuer_that_rotates() {
    let signed = signed("native-oauth-rotation").await;
    // Every token this issuer gives is inside the margin, so each request has to renew.
    signed.issuer.lock().unwrap().lifetime = 1;
    signed.login("first-access", -10, Some("first-refresh"));
    for _ in 0..4 {
        signed.ask().await.unwrap();
    }
    let records = signed.records();
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "turn_ended" && r["event"]["status"] == "completed")
            .count(),
        4
    );
    assert!(!records
        .iter()
        .any(|r| r["event"]["type"] == "provider_sign_in_needed"));
    let issuer = signed.issuer.lock().unwrap();
    assert!(issuer.issued >= 4);
    // Each refresh used the token the one before gave, so the rotation was kept.
    assert!(!issuer.seen.contains(&"first-access".to_owned()));
    assert!(issuer
        .forms
        .iter()
        .all(|form| form_field(form, "resource").is_none()
            && form_field(form, "client_secret").is_none()));
    drop(issuer);
    signed.secrets_are_nowhere();
}

#[tokio::test]
async fn an_issuer_that_cannot_be_reached_is_waited_out_and_the_login_stays() {
    let signed = signed("native-oauth-outage").await;
    signed.login("first-access", -10, Some("first-refresh"));
    {
        let mut issuer = signed.issuer.lock().unwrap();
        for _ in 0..3 {
            issuer.answers.push_back((503, String::new()));
        }
    }
    signed.ask().await.unwrap();
    let records = signed.records();
    assert!(records
        .iter()
        .any(|r| r["event"]["type"] == "provider_recovery"));
    assert_eq!(
        records
            .iter()
            .rev()
            .find(|r| r["event"]["type"] == "turn_ended")
            .unwrap()["event"]["status"],
        "completed"
    );
    assert!(!records
        .iter()
        .any(|r| r["event"]["type"] == "provider_sign_in_needed"));
}

#[tokio::test]
async fn a_refused_refresh_waits_for_a_sign_in_and_the_same_turn_goes_on() {
    let signed = Arc::new(signed("native-oauth-expired").await);
    signed.login("first-access", -10, Some("first-refresh"));
    signed
        .issuer
        .lock()
        .unwrap()
        .answers
        .push_back((400, json!({"error":"invalid_grant"}).to_string()));
    let turn_running = {
        let signed = signed.clone();
        tokio::spawn(async move { signed.ask().await })
    };
    // The turn says so and waits; it has not failed.
    for _ in 0..200 {
        let waiting = signed
            .native()
            .store
            .read(&signed.cwd, &signed.session)
            .is_ok_and(|records| {
                records
                    .iter()
                    .any(|r| r["event"]["type"] == "provider_sign_in_needed")
            });
        if waiting {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let records = signed.records();
    let notice = records
        .iter()
        .find(|r| r["event"]["type"] == "provider_sign_in_needed")
        .expect("the chat says what it needs");
    assert!(notice["event"]["message"]
        .as_str()
        .unwrap()
        .contains("Sign in"));
    assert!(!turn_running.is_finished());
    assert!(!records.iter().any(|r| r["event"]["type"] == "turn_ended"));

    // The user signs in with the browser flow, and PKCE goes with it.
    let native = signed.native();
    let profile = native.config.load().unwrap().id;
    let start = native
        .config
        .begin_sign_in(&profile, "browser")
        .await
        .unwrap();
    let page = Url::parse(start.answer["url"].as_str().unwrap()).unwrap();
    let field = |name: &str| {
        page.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    assert_eq!(field("client_id").as_deref(), Some("the-users-client"));
    assert_eq!(field("code_challenge_method").as_deref(), Some("S256"));
    assert_eq!(field("scope").as_deref(), Some("chat offline"));
    let callback = format!(
        "{}?code=the-code&state={}",
        field("redirect_uri").unwrap(),
        field("state").unwrap()
    );
    reqwest::Client::new().get(&callback).send().await.unwrap();
    start.result.await.unwrap().unwrap();
    {
        let issuer = signed.issuer.lock().unwrap();
        let exchange = issuer.forms.last().unwrap();
        assert_eq!(
            form_field(exchange, "grant_type").as_deref(),
            Some("authorization_code")
        );
        assert!(form_field(exchange, "code_verifier").is_some());
    }

    turn_running.await.unwrap().unwrap();
    let records = signed.records();
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "turn_started")
            .count(),
        1,
        "the same turn"
    );
    assert!(records
        .iter()
        .any(|r| r["event"]["type"] == "provider_sign_in_finished"));
    assert_eq!(
        records
            .iter()
            .rev()
            .find(|r| r["event"]["type"] == "turn_ended")
            .unwrap()["event"]["status"],
        "completed"
    );
    signed.secrets_are_nowhere();
}

#[tokio::test]
async fn stop_ends_the_wait_for_a_sign_in() {
    let signed = Arc::new(signed("native-oauth-stop").await);
    let turn_running = {
        let signed = signed.clone();
        tokio::spawn(async move { signed.ask().await })
    };
    for _ in 0..200 {
        if signed
            .native()
            .store
            .read(&signed.cwd, &signed.session)
            .is_ok_and(|records| {
                records
                    .iter()
                    .any(|r| r["event"]["type"] == "provider_sign_in_needed")
            })
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(signed.native().stop(&signed.session));
    let _ = turn_running.await.unwrap();
    assert_eq!(
        signed
            .records()
            .iter()
            .rev()
            .find(|r| r["event"]["type"] == "turn_ended")
            .unwrap()["event"]["status"],
        "cancelled"
    );
}

#[tokio::test]
async fn a_token_the_provider_refuses_is_renewed_once_and_then_the_login_is_over() {
    let signed = Arc::new(signed("native-oauth-refused").await);
    // Looks good by its expiry, and the provider knows better.
    signed.login("first-access", 3600, Some("first-refresh"));
    signed.issuer.lock().unwrap().valid.clear();
    signed.ask().await.unwrap();
    {
        let issuer = signed.issuer.lock().unwrap();
        assert_eq!(issuer.seen, vec!["first-access", "issued-access-1"]);
    }
    // Now the renewed token is refused too: only the user can help.
    signed.issuer.lock().unwrap().refuses = true;
    signed.issuer.lock().unwrap().seen.clear();
    let turn_running = {
        let signed = signed.clone();
        tokio::spawn(async move { signed.ask().await })
    };
    let mut waiting = false;
    for _ in 0..200 {
        let count = signed
            .native()
            .store
            .read(&signed.cwd, &signed.session)
            .map(|records| {
                records
                    .iter()
                    .filter(|r| r["event"]["type"] == "provider_sign_in_needed")
                    .count()
            })
            .unwrap_or(0);
        if count > 0 {
            waiting = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(waiting);
    assert_eq!(
        signed.issuer.lock().unwrap().seen,
        vec!["issued-access-1", "issued-access-2"]
    );
    assert_eq!(
        signed.native().config.get().unwrap()["hasApiKey"],
        false,
        "the login that was refused is over"
    );
    assert!(signed.native().stop(&signed.session));
    let _ = turn_running.await.unwrap();
}

#[tokio::test]
async fn a_changed_endpoint_never_receives_the_token() {
    let signed = signed("native-oauth-endpoint").await;
    signed.login("first-access", 3600, Some("first-refresh"));
    let native = signed.native();
    let before = native.config.load().unwrap().oauth.clone().unwrap();
    assert_eq!(before.bearer(None).await.unwrap(), "first-access");
    assert_eq!(native.config.get().unwrap()["hasApiKey"], true);

    native
        .config
        .update(&json!({"endpoint":format!("{}/other/chat/completions", signed.base)}))
        .unwrap();
    let after = native.config.load().unwrap().oauth.clone().unwrap();
    assert!(matches!(
        after.bearer(None).await,
        Err(provider_oauth::TokenProblem::SignInNeeded(_))
    ));
    assert_eq!(native.config.get().unwrap()["hasApiKey"], false);
}

#[tokio::test]
async fn two_requests_renew_once_on_an_issuer_that_refuses_a_second_use() {
    let signed = signed("native-oauth-single").await;
    signed.login("first-access", -10, Some("first-refresh"));
    let oauth = signed
        .native()
        .config
        .load()
        .unwrap()
        .oauth
        .clone()
        .unwrap();
    let (one, two) = tokio::join!(oauth.bearer(None), oauth.bearer(None));
    assert_eq!(one.unwrap(), "issued-access-1");
    assert_eq!(two.unwrap(), "issued-access-1");
    assert_eq!(signed.issuer.lock().unwrap().issued, 1);
}

#[tokio::test]
async fn the_device_flow_polls_until_the_user_has_finished() {
    let signed = signed("native-oauth-device").await;
    let native = signed.native();
    let id = native.config.load().unwrap().id;
    let start = native.config.begin_sign_in(&id, "device").await.unwrap();
    assert_eq!(start.answer["userCode"], "ABCD-EFGH");
    assert_eq!(
        start.answer["verificationUri"],
        "https://issuer.invalid/activate"
    );
    start.result.await.unwrap().unwrap();
    assert_eq!(signed.issuer.lock().unwrap().device_polls, 2);
    signed.ask().await.unwrap();
    signed.secrets_are_nowhere();
}

#[tokio::test]
async fn on_windows_the_tokens_are_in_the_credential_store_and_never_in_the_file() {
    let signed = signed("native-oauth-store").await;
    let store = Arc::new(FakeCredentialStore::new(
        CredentialStoreKind::WindowsCredentialManager,
    ));
    signed.native().config.set_credential_store(store.clone());
    signed.login("first-access", 3600, Some("first-refresh"));
    let file = signed
        .rig
        .paths
        .data_dir()
        .join("native-provider-oauth.json");
    let text = std::fs::read_to_string(file).unwrap();
    assert!(
        !text.contains("first-access") && !text.contains("first-refresh"),
        "{text}"
    );
    assert_eq!(
        signed
            .native()
            .config
            .load()
            .unwrap()
            .oauth
            .unwrap()
            .bearer(None)
            .await
            .unwrap(),
        "first-access"
    );
    // A closed store costs no login: it reads as an outage, which is waited out.
    store.fail("the store is closed");
    assert!(matches!(
        signed
            .native()
            .config
            .load()
            .unwrap()
            .oauth
            .unwrap()
            .bearer(None)
            .await,
        Err(provider_oauth::TokenProblem::Unavailable(_))
    ));
}

#[test]
fn the_sign_in_details_hold_no_secret_and_only_safe_addresses() {
    let check = |oauth: Value, complete: bool| {
        provider_oauth::validate(&json!({"credentialSource":"oauth","oauth":oauth}), complete)
    };
    let good = json!({"authorizationUrl":"https://i.invalid/a","tokenUrl":"https://i.invalid/t","clientId":"c","scopes":"x"});
    assert!(check(good.clone(), true).is_ok());
    assert!(check(json!({"clientSecret":"s"}), false).is_err());
    assert!(check(json!({"tokenUrl":"http://i.invalid/t"}), false).is_err());
    assert!(check(json!({"tokenUrl":"http://127.0.0.1:9/t"}), false).is_ok());
    assert!(check(json!({"tokenUrl":"https://i.invalid/t"}), true).is_err());
    assert!(provider_oauth::validate(&json!({"credentialSource":"oauth"}), true).is_err());
    // A profile with an API key is not asked about any of this, and has no sign-in.
    assert!(provider_oauth::validate(&json!({"credentialSource":"stored"}), true).is_ok());
}

#[tokio::test]
async fn the_api_key_path_is_unchanged() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-oauth-key");
    let gateway = Gateway::new(vec![Reply::final_text("answered")]).await;
    configure(&rig, &gateway, "native-oauth-key", &cwd);
    let profile = rig.services.native.config.load().unwrap();
    assert!(profile.oauth.is_none());
    assert_eq!(profile.api_key, "mock-native-secret");
    rig.services
        .native
        .execute(turn("native-oauth-key", &cwd, "hello"), "key")
        .await
        .unwrap();
}
