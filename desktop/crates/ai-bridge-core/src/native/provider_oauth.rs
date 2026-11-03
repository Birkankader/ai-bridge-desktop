//! Signing in to a provider profile with the user's own OAuth 2.1 issuer details: authorization code
//! with PKCE (S256) in the browser, or the device flow where the issuer offers one. A public client, so
//! no client secret, and no vendor's client id is built in: the profile holds what the user entered.
//!
//! The tokens live as native MCP OAuth tokens do, through the same [`OAuth`] store and under its own
//! name: in Credential Manager on Windows with only where to find them in the file, elsewhere in the
//! file (mode 0600 on Unix). A token is bound to the issuer details and the endpoint of the profile,
//! so a changed endpoint never receives it. It is never rendered, logged or journaled.
//!
//! A chat may run for days. A refresh that cannot reach the issuer is an outage, waited out like any
//! other; a refresh the issuer refuses pauses the request until the user signs in, and the turn goes on.
use super::mcp::oauth::{self, Lookup, OAuth, Refreshed, Token, TokenFields};
use crate::{credential_store::CredentialStore, Paths};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::sync::oneshot;
use url::Url;

const CREDENTIAL_PREFIX: &str = "ai-bridge/native-provider-oauth/";
/// A token this close to its expiry is renewed first: a long request must not start on its last second.
const EXPIRY_MARGIN_SECONDS: i64 = 60;
const MAX_FIELD: usize = 2048;
const FIELDS: [&str; 5] = [
    "authorizationUrl",
    "tokenUrl",
    "clientId",
    "scopes",
    "deviceAuthorizationUrl",
];
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
const DEVICE_LIMIT_SECONDS: u64 = 15 * 60;
const SIGN_IN_NEEDED: &str =
    "Sign in to this provider again in Settings. The turn goes on from here after the sign-in.";
const NOT_RENEWED: &str = "Provider connection failed (the sign-in could not be renewed).";
const NOT_READ: &str = "Provider connection failed (the sign-in could not be read).";

/// The issuer details of a profile, as far as they are filled in. A field this app does not know is
/// refused rather than kept, because the object is shown back: a client secret must not get in here.
pub fn validate(profile: &Value, require_complete: bool) -> Result<(), String> {
    let details = &profile["oauth"];
    let signs_in = profile["credentialSource"] == "oauth";
    if !details.is_null() {
        let object = details
            .as_object()
            .ok_or("The sign-in details are not valid.")?;
        for (name, value) in object {
            if !FIELDS.contains(&name.as_str()) {
                return Err(format!("Unknown sign-in detail: {name}."));
            }
            let text = value.as_str().ok_or("The sign-in details must be text.")?;
            if text.len() > MAX_FIELD {
                return Err("A sign-in detail is too long.".into());
            }
            if name.ends_with("Url") && !text.is_empty() {
                oauth::safe_url(text)
                    .map_err(|_| "Sign-in URLs must use HTTPS (loopback HTTP is allowed).")?;
            }
        }
    }
    if signs_in && require_complete {
        let set = |name: &str| details[name].as_str().is_some_and(|text| !text.is_empty());
        if !set("tokenUrl")
            || !set("clientId")
            || !(set("authorizationUrl") || set("deviceAuthorizationUrl"))
        {
            return Err("Enter the sign-in details of this provider.".into());
        }
    }
    Ok(())
}

/// What a token is bound to. Any change here means the login belongs to something else.
fn revision(profile: &Value) -> String {
    let details = &profile["oauth"];
    super::mcp::hash(&json!({
        "authorizationUrl": details["authorizationUrl"],
        "tokenUrl": details["tokenUrl"],
        "clientId": details["clientId"],
        "scopes": details["scopes"],
        "endpoint": profile["endpoint"],
    }))
}

/// Why there is no token for a request.
#[derive(Debug, PartialEq)]
pub enum TokenProblem {
    /// Only the user can help.
    SignInNeeded(String),
    /// Time can help: reads as an outage.
    Unavailable(String),
}
impl TokenProblem {
    pub fn message(self) -> String {
        match self {
            Self::SignInNeeded(message) | Self::Unavailable(message) => message,
        }
    }
}

/// A sign-in that started: what to show the user, and how it ends.
pub struct SignInStart {
    /// `{url}`, or `{userCode, verificationUri, verificationUriComplete?, expiresIn}`.
    pub answer: Value,
    pub result: oneshot::Receiver<Result<(), String>>,
}

pub struct ProviderSignIn {
    tokens: OAuth,
    /// One renewal at a time: a provider that rotates refresh tokens refuses the second use of one,
    /// and that must not look like the end of the login.
    renewing: tokio::sync::Mutex<()>,
    signed_in: tokio::sync::Notify,
    flows: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl ProviderSignIn {
    pub fn new(paths: &Paths) -> Self {
        Self {
            tokens: OAuth::at(
                paths.data_dir().join("native-provider-oauth.json"),
                CREDENTIAL_PREFIX,
            ),
            renewing: tokio::sync::Mutex::new(()),
            signed_in: tokio::sync::Notify::new(),
            flows: Mutex::new(HashMap::new()),
        }
    }
    pub fn set_credential_store(&self, store: Arc<dyn CredentialStore>) {
        self.tokens.set_credential_store(store);
    }
    /// What a request of this profile asks for its token. `None` for a profile with an API key.
    pub fn for_profile(self: &Arc<Self>, id: &str, profile: &Value) -> Option<Arc<ProfileOAuth>> {
        (profile["credentialSource"] == "oauth").then(|| {
            Arc::new(ProfileOAuth {
                sign_in: self.clone(),
                id: id.to_owned(),
                revision: revision(profile),
            })
        })
    }
    pub fn signed_in(&self, id: &str, profile: &Value) -> bool {
        self.tokens.holds(id, &revision(profile))
    }
    /// Sign out, or a deleted profile. A chat that needs the provider after this waits for a sign-in.
    pub fn clear(&self, id: &str) {
        self.cancel(id);
        self.tokens.clear(id);
    }
    pub fn cancel(&self, id: &str) {
        if let Some(cancel) = super::lock(&self.flows).remove(id) {
            cancel.store(true, Ordering::SeqCst);
        }
    }
    fn begin_flow(&self, id: &str) -> Arc<AtomicBool> {
        let cancel = Arc::new(AtomicBool::new(false));
        if let Some(earlier) = super::lock(&self.flows).insert(id.to_owned(), cancel.clone()) {
            earlier.store(true, Ordering::SeqCst);
        }
        cancel
    }
    fn finish_flow(
        self: &Arc<Self>,
        id: &str,
        profile: &Value,
        cancel: &Arc<AtomicBool>,
        fields: TokenFields,
    ) -> Result<(), String> {
        let details = &profile["oauth"];
        let text = |name: &str| details[name].as_str().unwrap_or("").to_owned();
        let token = Token::signed_in(
            revision(profile),
            profile["endpoint"].as_str().unwrap_or("").to_owned(),
            text("authorizationUrl"),
            text("tokenUrl"),
            text("clientId"),
            fields,
        );
        self.tokens
            .save(id, token)
            .map_err(|error| format!("The sign-in could not be stored: {error}"))?;
        let mut flows = super::lock(&self.flows);
        if flows
            .get(id)
            .is_some_and(|known| Arc::ptr_eq(known, cancel))
        {
            flows.remove(id);
        }
        drop(flows);
        self.signed_in.notify_waiters();
        Ok(())
    }
    /// Starts a flow. `browser` is the authorization code with PKCE and `device` the device flow.
    pub async fn begin(
        self: &Arc<Self>,
        id: &str,
        profile: &Value,
        flow: &str,
    ) -> Result<SignInStart, String> {
        match flow {
            "browser" => self.begin_browser(id, profile).await,
            "device" => self.begin_device(id, profile).await,
            _ => Err("Unknown sign-in flow.".into()),
        }
    }
    async fn begin_browser(
        self: &Arc<Self>,
        id: &str,
        profile: &Value,
    ) -> Result<SignInStart, String> {
        let details = &profile["oauth"];
        let endpoint = details["authorizationUrl"]
            .as_str()
            .filter(|url| !url.is_empty())
            .ok_or("This provider has no authorization URL; use a code instead.")?;
        let endpoint = oauth::safe_url(endpoint)?;
        let token_url = details["tokenUrl"].as_str().unwrap_or("").to_owned();
        let client_id = details["clientId"].as_str().unwrap_or("").to_owned();
        let scopes = details["scopes"].as_str().filter(|s| !s.is_empty());
        let http = oauth::client()?;
        let (listener, redirect_uri) = oauth::bind_callback().await?;
        let (url, verifier, state) =
            oauth::authorization_url(&endpoint, &client_id, &redirect_uri, scopes, None);
        let cancel = self.begin_flow(id);
        let (sender, result) = oneshot::channel();
        let (sign_in, id, profile) = (self.clone(), id.to_owned(), profile.clone());
        tokio::spawn(async move {
            let outcome = oauth::serve_callback(
                listener,
                &state,
                cancel.clone(),
                &http,
                &token_url,
                &client_id,
                None,
                &redirect_uri,
                &verifier,
                None,
            )
            .await
            .and_then(|fields| sign_in.finish_flow(&id, &profile, &cancel, fields));
            let _ = sender.send(outcome);
        });
        Ok(SignInStart {
            answer: json!({"url": url.to_string()}),
            result,
        })
    }
    async fn begin_device(
        self: &Arc<Self>,
        id: &str,
        profile: &Value,
    ) -> Result<SignInStart, String> {
        let details = &profile["oauth"];
        let device_url = details["deviceAuthorizationUrl"]
            .as_str()
            .filter(|url| !url.is_empty())
            .ok_or("This provider has no device authorization URL.")?;
        let device_url = oauth::safe_url(device_url)?;
        let token_url = oauth::safe_url(details["tokenUrl"].as_str().unwrap_or(""))?;
        let client_id = details["clientId"].as_str().unwrap_or("").to_owned();
        let mut pairs = vec![("client_id".to_string(), client_id.clone())];
        if let Some(scopes) = details["scopes"].as_str().filter(|s| !s.is_empty()) {
            pairs.push(("scope".to_string(), scopes.to_owned()));
        }
        let http = oauth::client()?;
        let (status, value) = oauth::post_form_answer(&http, &device_url, &pairs).await?;
        let value = value
            .filter(|_| (200..300).contains(&status))
            .ok_or_else(|| format!("The issuer did not start a device sign-in (HTTP {status})."))?;
        let device_code = value["device_code"]
            .as_str()
            .filter(|code| !code.is_empty())
            .ok_or("The issuer did not start a device sign-in.")?
            .to_owned();
        let user_code = value["user_code"]
            .as_str()
            .ok_or("The issuer did not start a device sign-in.")?;
        let verification = value["verification_uri"]
            .as_str()
            .or_else(|| value["verification_url"].as_str())
            .ok_or("The issuer did not start a device sign-in.")?;
        // What the issuer sends is opened by the host, so it passes the same check as what the user
        // entered: no other scheme gets to the operating system's opener.
        oauth::safe_url(verification)?;
        let complete = value["verification_uri_complete"]
            .as_str()
            .filter(|url| oauth::safe_url(url).is_ok());
        let expires_in = value["expires_in"]
            .as_u64()
            .unwrap_or(DEVICE_LIMIT_SECONDS)
            .min(DEVICE_LIMIT_SECONDS);
        let interval = value["interval"].as_u64().unwrap_or(5).max(1);
        let mut answer = json!({
            "userCode": user_code,
            "verificationUri": verification,
            "expiresIn": expires_in,
        });
        if let Some(complete) = complete {
            answer["verificationUriComplete"] = json!(complete);
        }
        let cancel = self.begin_flow(id);
        let (sender, result) = oneshot::channel();
        let (sign_in, id, profile) = (self.clone(), id.to_owned(), profile.clone());
        tokio::spawn(async move {
            let outcome = poll_device(
                &http,
                &token_url,
                &client_id,
                &device_code,
                interval,
                expires_in,
                &cancel,
            )
            .await
            .and_then(|fields| sign_in.finish_flow(&id, &profile, &cancel, fields));
            let _ = sender.send(outcome);
        });
        Ok(SignInStart { answer, result })
    }
}

/// RFC 8628 polling. A network that fails for a moment is not the end of a sign-in the user is doing on
/// another device; only the issuer's own answer or the time limit is.
async fn poll_device(
    http: &reqwest::Client,
    token_url: &Url,
    client_id: &str,
    device_code: &str,
    interval: u64,
    expires_in: u64,
    cancel: &AtomicBool,
) -> Result<TokenFields, String> {
    let pairs = [
        ("grant_type".to_string(), DEVICE_GRANT.to_string()),
        ("device_code".to_string(), device_code.to_string()),
        ("client_id".to_string(), client_id.to_string()),
    ];
    let deadline = tokio::time::Instant::now() + Duration::from_secs(expires_in);
    let mut wait = Duration::from_secs(interval);
    loop {
        let until = tokio::time::Instant::now() + wait;
        while tokio::time::Instant::now() < until {
            if cancel.load(Ordering::SeqCst) {
                return Err("The sign-in was cancelled.".into());
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if tokio::time::Instant::now() >= deadline {
            return Err("The sign-in timed out.".into());
        }
        let Ok((status, value)) = oauth::post_form_answer(http, token_url, &pairs).await else {
            continue;
        };
        let value = value.unwrap_or(Value::Null);
        if (200..300).contains(&status) {
            return oauth::token_from(&value);
        }
        match value["error"].as_str() {
            Some("authorization_pending") => {}
            Some("slow_down") => wait += Duration::from_secs(5),
            Some("access_denied") => return Err("The sign-in was refused.".into()),
            Some("expired_token") => return Err("The sign-in timed out.".into()),
            _ if status >= 500 || status == 429 => {}
            _ => return Err(format!("The issuer refused the sign-in (HTTP {status}).")),
        }
    }
}

/// One profile's way to a token, carried on [`super::config::Profile`].
pub struct ProfileOAuth {
    sign_in: Arc<ProviderSignIn>,
    id: String,
    revision: String,
}

impl ProfileOAuth {
    pub fn profile_id(&self) -> &str {
        &self.id
    }
    /// Resolves when a sign-in finished in this process.
    pub async fn signed_in(&self) {
        self.sign_in.signed_in.notified().await;
    }
    fn current(&self) -> Result<Option<Token>, TokenProblem> {
        match self.sign_in.tokens.lookup(&self.id, &self.revision) {
            Lookup::Found(token) => Ok(Some(*token)),
            Lookup::Missing => Ok(None),
            Lookup::Unavailable => Err(TokenProblem::Unavailable(NOT_READ.into())),
        }
    }
    #[cfg(test)]
    pub(crate) fn store_for_test(
        &self,
        token_url: &str,
        access: &str,
        seconds: i64,
        refresh: Option<&str>,
    ) {
        let expires = crate::time::now_millis() / 1000 + seconds;
        let token = Token::signed_in(
            self.revision.clone(),
            String::new(),
            String::new(),
            token_url.to_owned(),
            "the-users-client".to_owned(),
            (
                access.to_owned(),
                "Bearer".to_owned(),
                Some(expires),
                refresh.map(str::to_owned),
                None,
            ),
        );
        self.sign_in.tokens.save(&self.id, token).unwrap();
    }
    /// The provider refused this token after it was renewed, so this login is over.
    pub fn sign_out_token(&self, token: &str) {
        if let Ok(Some(current)) = self.current() {
            if current.access_token == token {
                self.sign_in.tokens.clear(&self.id);
            }
        }
    }
    /// The token for one request. `stale` is one the provider just refused, which is renewed whatever
    /// its expiry says. Nothing here ever waits for the user: that is the caller's.
    pub async fn bearer(&self, stale: Option<&str>) -> Result<String, TokenProblem> {
        let now = crate::time::now_millis() / 1000;
        let good = |token: &Token| {
            token
                .expires_at
                .is_none_or(|expiry| expiry > now + EXPIRY_MARGIN_SECONDS)
                && stale != Some(token.access_token.as_str())
        };
        let needed = || TokenProblem::SignInNeeded(SIGN_IN_NEEDED.into());
        let token = self.current()?.ok_or_else(needed)?;
        if good(&token) {
            return Ok(token.access_token);
        }
        let _renewing = self.sign_in.renewing.lock().await;
        // Whoever held the lock may have renewed it already.
        let token = self.current()?.ok_or_else(needed)?;
        if good(&token) {
            return Ok(token.access_token);
        }
        match oauth::refresh(&token, false).await {
            Ok(Refreshed::Token(next)) => {
                let access = next.access_token.clone();
                // This token works whether or not it could be saved.
                if let Err(error) = self.sign_in.tokens.save(&self.id, *next) {
                    tracing::warn!("Renewed provider token could not be saved: {error}");
                }
                Ok(access)
            }
            Ok(Refreshed::Refused) => {
                // Another process of this app (a console run) may have used the same refresh token.
                match self.current()? {
                    Some(newer) if newer.refresh_token != token.refresh_token && good(&newer) => {
                        return Ok(newer.access_token);
                    }
                    _ => {}
                }
                self.sign_in.tokens.clear(&self.id);
                Err(needed())
            }
            // The issuer cannot be reached. A token that has not really run out is still worth trying.
            Err(_) if stale.is_none() && token.expires_at.is_some_and(|expiry| expiry > now) => {
                Ok(token.access_token)
            }
            Err(_) => Err(TokenProblem::Unavailable(NOT_RENEWED.into())),
        }
    }
}
