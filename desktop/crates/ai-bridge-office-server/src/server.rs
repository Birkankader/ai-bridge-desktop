//! The HTTP side: one hyper HTTP/1.1 connection task per client, the routes of `/v1` (the room, the
//! shop, looks, the office's things, gifts, the music box, interactions and snowmen) and the admin page, and the background work (saving `office.json`, making the day's
//! snapshot).
//!
//! The state sits behind one `std::sync::Mutex`, held only for the few microseconds of a change and
//! never across an `.await`. Reading a body, serializing an answer and writing the file all happen
//! outside it.

use std::convert::Infallible;
use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full, LengthLimitError, Limited};
use hyper::body::Body;
use hyper::header::{self, HeaderValue};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use jiff::civil::Date;
use serde::Serialize;
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::{watch, Semaphore};
use tracing::{debug, info, warn};

use crate::admin::{self, FoosballPage, MusicPage, Notice, PasswordForm};
use crate::auth::{self, PasswordHash, Sessions, Throttle};
use crate::board;
use crate::campaigns::Offer;
use crate::catalog::Catalog;
use crate::chat::{self, Chat};
use crate::config::AdminSecret;
use crate::foosball;
use crate::moderation::{self, Act, Rules};
use crate::organization::{self, Organization};
use crate::protocol::{self, MAX_BODY, PROTOCOL};
use crate::roam;
use crate::scene::{self, Scene, ThemeChoice, VisitorRule};
use crate::snow;
use crate::songs::SongForm;
use crate::state::{ArrangeAnswer, GiftAnswer, RoomAnswer};
use crate::state::{Joined, Left, LookAnswer, Refusal, ShopAnswer, State};
use crate::store;

/// The most connections served at once; the rest wait in the listen queue.
pub const MAX_CONNECTIONS: usize = 1024;
/// How long a client may take to send a request's headers (also the idle time of a kept connection).
pub const HEADER_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a client may take to send a body.
pub const BODY_TIMEOUT: Duration = Duration::from_secs(30);
/// How often a changed state is written: at most this often, so a busy office costs one write a beat.
pub const SAVE_EVERY: Duration = Duration::from_secs(5);
/// How often the date is checked for a new leaderboard snapshot.
pub const DAY_CHECK_EVERY: Duration = Duration::from_secs(60);

/// One moment of the server's clock: milliseconds since the epoch and the local calendar day,
/// read together so a request never sees them disagree.
#[derive(Debug, Clone, Copy)]
pub struct Now {
    pub ms: u64,
    pub today: Date,
}

impl Now {
    pub fn system() -> Now {
        let zoned = jiff::Zoned::now();
        Now {
            ms: u64::try_from(zoned.timestamp().as_millisecond()).unwrap_or(0),
            today: zoned.date(),
        }
    }
}

/// The running office: its state, where it is saved and who may open the admin pages.
pub struct Office {
    state: Mutex<State>,
    file: PathBuf,
    /// The change count last written; held across a write so two writes never overlap.
    saved: tokio::sync::Mutex<u64>,
    /// The admin password's salted hash and the file that keeps it; never the password.
    admin: Mutex<Option<AdminSecret>>,
    /// The sessions right passwords opened. In memory only.
    sessions: Sessions,
    /// The brake on wrong passwords.
    throttle: Throttle,
    /// What the forms of the admin pages carry while no password is set, when the pages open only
    /// from this machine and there is no session to bind a token to. New at every start.
    local_csrf: String,
    /// The rounds a new password is hashed with.
    rounds: u32,
    /// In memory only, never saved.
    chat: Chat,
}

impl Office {
    /// Reads `office.json` in `data` (made when missing), makes the snapshot if it is missing or
    /// old, and seats everyone a file from before seats left without one. A file that cannot be read
    /// is an error, never an empty start.
    pub fn open(data: &std::path::Path, admin: Option<AdminSecret>) -> Result<Office, String> {
        let mut state = store::load(data)?;
        let now = Now::system();
        state.ensure_snapshot(now.today, now.ms);
        state.seat_everyone(now.ms);
        Ok(Office {
            state: Mutex::new(state),
            file: store::file_path(data),
            saved: tokio::sync::Mutex::new(0),
            admin: Mutex::new(admin),
            sessions: Sessions::default(),
            throttle: Throttle::default(),
            local_csrf: auth::hex(&auth::random::<16>()?),
            rounds: auth::ITERATIONS,
            chat: Chat::new(now.ms, chat::HOLD),
        })
    }

    /// Hashes a new admin password with `rounds` rounds instead of [`auth::ITERATIONS`] (for tests,
    /// where a debug build would take seconds).
    pub fn with_password_rounds(mut self, rounds: u32) -> Office {
        self.rounds = rounds;
        self
    }

    /// The admin password as it is held now.
    fn secret(&self) -> Option<AdminSecret> {
        self.admin
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Whether `visitor` may open the admin pages.
    fn access(&self, visitor: &Visitor, now: u64) -> Access {
        if self.has_admin_password() {
            let csrf = visitor
                .cookie
                .as_deref()
                .and_then(|token| self.sessions.check(token, now));
            return match csrf {
                Some(csrf) => Access::Allowed {
                    csrf,
                    session: true,
                },
                None => Access::Login,
            };
        }
        if !visitor.peer.ip().to_canonical().is_loopback() {
            return Access::Forbidden(
                "without an admin password the admin page opens only on the server machine",
            );
        }
        // A page of another site whose name was pointed at this machine would otherwise be read by
        // that site, form token and all: the browser would call it the same origin.
        if !visitor.host.as_deref().is_some_and(names_this_machine) {
            return Access::Forbidden(
                "without an admin password the admin page opens only as localhost or 127.0.0.1",
            );
        }
        Access::Allowed {
            csrf: self.local_csrf.clone(),
            session: false,
        }
    }

    /// Holds a chat wait up to `hold` instead of [`chat::HOLD`] (for tests).
    pub fn with_chat_hold(mut self, hold: Duration) -> Office {
        self.chat = Chat::new(Now::system().ms, hold);
        self
    }

    /// The chat of this run.
    pub fn chat(&self) -> &Chat {
        &self.chat
    }

    /// Sells from `catalog` (the built-in one at `--price-percent`).
    pub fn with_catalog(self, catalog: Catalog) -> Office {
        self.state().set_catalog(catalog);
        self
    }

    /// The state. A handler that panicked mid-change leaves the lock poisoned; the office keeps
    /// serving with what it has rather than refusing everyone from then on.
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn file(&self) -> &std::path::Path {
        &self.file
    }

    pub fn has_admin_password(&self) -> bool {
        self.admin
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some()
    }

    /// Writes `office.json` when anything changed since the last write, without the gifts and the
    /// sends no one sees or counts any more.
    pub async fn save(&self) -> Result<(), String> {
        let mut saved = self.saved.lock().await;
        let (bytes, changes) = {
            let mut state = self.state();
            if state.changes() == *saved {
                return Ok(());
            }
            let now = Now::system().ms;
            state.forget_old_gifts(now);
            state.forget_old_plays(now);
            (state.to_file(), state.changes())
        };
        let path = self.file.clone();
        let written = tokio::task::spawn_blocking(move || store::write_atomically(&path, &bytes))
            .await
            .map_err(|e| e.to_string())
            .and_then(|result| result.map_err(|e| e.to_string()));
        match written {
            Ok(()) => {
                *saved = changes;
                Ok(())
            }
            Err(e) => Err(format!("cannot write {}: {e}", self.file.display())),
        }
    }

    /// Makes the snapshot when the date changed.
    pub fn check_day(&self, now: Now) {
        let mut state = self.state();
        if state.ensure_snapshot(now.today, now.ms) {
            if let Some(snapshot) = state.snapshot() {
                info!(
                    as_of = %snapshot.as_of,
                    day = snapshot.periods.day.len(),
                    week = snapshot.periods.week.len(),
                    month = snapshot.periods.month.len(),
                    "made the leaderboard snapshot"
                );
            }
        }
    }
}

/// Serves `listener` until `shutdown` completes, then writes the state a last time. The error is
/// that last write's.
pub async fn serve(
    office: Arc<Office>,
    listener: TcpListener,
    shutdown: impl Future<Output = ()>,
) -> Result<(), String> {
    let (stop, stopped) = watch::channel(false);
    let background = tokio::spawn(background(office.clone(), stopped));
    let limit = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    tokio::pin!(shutdown);
    loop {
        let permit = tokio::select! {
            biased;
            () = &mut shutdown => break,
            permit = limit.clone().acquire_owned() => match permit {
                Ok(permit) => permit,
                Err(_) => break,
            },
        };
        let (stream, peer) = tokio::select! {
            biased;
            () = &mut shutdown => break,
            accepted = listener.accept() => match accepted {
                Ok(accepted) => accepted,
                Err(e) => {
                    // Usually out of file handles; pausing keeps the loop from spinning on it.
                    warn!("accept failed: {e}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            },
        };
        let _ = stream.set_nodelay(true);
        let office = office.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let service = service_fn(move |request| {
                let office = office.clone();
                async move { Ok::<_, Infallible>(route(&office, peer, request).await) }
            });
            let mut builder = http1::Builder::new();
            builder
                .timer(TokioTimer::new())
                .header_read_timeout(HEADER_TIMEOUT);
            if let Err(e) = builder
                .serve_connection(TokioIo::new(stream), service)
                .await
            {
                debug!(%peer, "connection ended: {e}");
            }
        });
    }
    let _ = stop.send(true);
    let _ = background.await;
    office.save().await
}

/// Saves at most every `SAVE_EVERY` and checks the date every `DAY_CHECK_EVERY`, until stopped. A
/// save runs to its end before the stop is seen, so the last save never races it.
async fn background(office: Arc<Office>, mut stopped: watch::Receiver<bool>) {
    let mut save = tokio::time::interval(SAVE_EVERY);
    save.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut day = tokio::time::interval(DAY_CHECK_EVERY);
    day.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = save.tick() => {
                if let Err(e) = office.save().await {
                    warn!("{e}; trying again in {} s", SAVE_EVERY.as_secs());
                }
            }
            _ = day.tick() => office.check_day(Now::system()),
            _ = stopped.changed() => break,
        }
    }
}

/// The routes the server knows, and the method each takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    Presence,
    Leave,
    Buy,
    Equip,
    Look,
    Chat,
    ChatWait,
    Arrange,
    RoomBuy,
    RoomPlace,
    RoomSwitch,
    /// Writes on a whiteboard of the office, wipes a note off or reports one.
    Board,
    /// The organization's settings, for an app that has another version of them.
    Organization,
    Roam,
    Gift,
    MusicCoin,
    MusicPlay,
    FoosballStart,
    FoosballAccept,
    FoosballLeave,
    FoosballFrame,
    Interact,
    Snowman,
    Health,
    AdminPage,
    AdminJson,
    AdminLogin,
    AdminLogout,
    AdminPerson,
    AdminSettings,
    AdminAct,
    AdminRules,
    AdminScene,
    AdminSnowClear,
    AdminMusic,
    AdminSongSave,
    AdminSongRemove,
    AdminSongsReset,
    AdminCampaigns,
    AdminCampaignSwitch,
    AdminCampaignRemove,
    AdminFoosball,
    AdminBoard,
    AdminOrganization,
    AdminPassword,
}

/// The methods a route takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Takes {
    Get,
    Post,
    /// A page and the form it holds, at one address.
    Both,
}

impl Takes {
    /// HEAD is a GET without its body; hyper leaves the body out of the answer.
    fn allows(self, method: &Method) -> bool {
        let get = *method == Method::GET || *method == Method::HEAD;
        let post = *method == Method::POST;
        match self {
            Takes::Get => get,
            Takes::Post => post,
            Takes::Both => get || post,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Takes::Get => "GET",
            Takes::Post => "POST",
            Takes::Both => "GET or POST",
        }
    }

    fn allow(self) -> &'static str {
        match self {
            Takes::Get => "GET, HEAD",
            Takes::Post => "POST",
            Takes::Both => "GET, HEAD, POST",
        }
    }
}

impl Route {
    fn find(path: &str) -> Option<Route> {
        match path {
            "/v1/presence" => Some(Route::Presence),
            "/v1/leave" => Some(Route::Leave),
            "/v1/shop/buy" => Some(Route::Buy),
            "/v1/shop/equip" => Some(Route::Equip),
            "/v1/look" => Some(Route::Look),
            "/v1/chat" => Some(Route::Chat),
            "/v1/chat/wait" => Some(Route::ChatWait),
            "/v1/desk/arrange" => Some(Route::Arrange),
            "/v1/room/buy" => Some(Route::RoomBuy),
            "/v1/room/place" => Some(Route::RoomPlace),
            "/v1/room/switch" => Some(Route::RoomSwitch),
            "/v1/roam" => Some(Route::Roam),
            "/v1/gift" => Some(Route::Gift),
            "/v1/music/coin" => Some(Route::MusicCoin),
            "/v1/music/play" => Some(Route::MusicPlay),
            "/v1/foosball/start" => Some(Route::FoosballStart),
            "/v1/foosball/accept" => Some(Route::FoosballAccept),
            "/v1/foosball/leave" => Some(Route::FoosballLeave),
            "/v1/foosball/frame" => Some(Route::FoosballFrame),
            "/v1/interact" => Some(Route::Interact),
            "/v1/snowman" => Some(Route::Snowman),
            "/v1/board" => Some(Route::Board),
            "/v1/organization" => Some(Route::Organization),
            "/v1/health" => Some(Route::Health),
            "/" => Some(Route::AdminPage),
            "/admin.json" => Some(Route::AdminJson),
            "/admin/login" => Some(Route::AdminLogin),
            "/admin/logout" => Some(Route::AdminLogout),
            "/admin/person" => Some(Route::AdminPerson),
            "/admin/settings" => Some(Route::AdminSettings),
            "/admin/act" => Some(Route::AdminAct),
            "/admin/rules" => Some(Route::AdminRules),
            "/admin/scene" => Some(Route::AdminScene),
            "/admin/snow/clear" => Some(Route::AdminSnowClear),
            "/admin/music" => Some(Route::AdminMusic),
            "/admin/music/song" => Some(Route::AdminSongSave),
            "/admin/music/remove" => Some(Route::AdminSongRemove),
            "/admin/music/reset" => Some(Route::AdminSongsReset),
            "/admin/campaigns" => Some(Route::AdminCampaigns),
            "/admin/campaigns/switch" => Some(Route::AdminCampaignSwitch),
            "/admin/campaigns/remove" => Some(Route::AdminCampaignRemove),
            "/admin/foosball" => Some(Route::AdminFoosball),
            "/admin/board" => Some(Route::AdminBoard),
            "/admin/organization" => Some(Route::AdminOrganization),
            "/admin/password" => Some(Route::AdminPassword),
            _ => None,
        }
    }

    fn takes(self) -> Takes {
        match self {
            Route::Presence | Route::Leave | Route::Buy | Route::Equip | Route::Look => Takes::Post,
            Route::Chat | Route::ChatWait => Takes::Post,
            Route::Arrange | Route::RoomBuy | Route::RoomPlace | Route::Interact => Takes::Post,
            Route::Gift | Route::Snowman | Route::Board => Takes::Post,
            Route::RoomSwitch | Route::Roam | Route::Organization => Takes::Post,
            Route::MusicCoin | Route::MusicPlay => Takes::Post,
            Route::FoosballStart | Route::FoosballAccept => Takes::Post,
            Route::FoosballLeave | Route::FoosballFrame => Takes::Post,
            Route::Health | Route::AdminPage | Route::AdminJson => Takes::Get,
            Route::AdminPerson | Route::AdminSettings | Route::AdminMusic => Takes::Get,
            Route::AdminLogin | Route::AdminCampaigns => Takes::Both,
            Route::AdminFoosball | Route::AdminBoard | Route::AdminOrganization => Takes::Both,
            Route::AdminCampaignSwitch | Route::AdminCampaignRemove => Takes::Post,
            Route::AdminLogout | Route::AdminAct | Route::AdminRules | Route::AdminPassword => {
                Takes::Post
            }
            Route::AdminScene | Route::AdminSnowClear => Takes::Post,
            Route::AdminSongSave | Route::AdminSongRemove | Route::AdminSongsReset => Takes::Post,
        }
    }
}

pub(crate) type Answer = Response<Full<Bytes>>;

/// Answers one request.
pub async fn route<B>(office: &Office, peer: SocketAddr, request: Request<B>) -> Answer
where
    B: Body<Data = Bytes>,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let Some(route) = Route::find(request.uri().path()) else {
        return error(StatusCode::NOT_FOUND, "no such path");
    };
    let takes = route.takes();
    if !takes.allows(request.method()) {
        let mut answer = error(
            StatusCode::METHOD_NOT_ALLOWED,
            &format!("{} takes {}", request.uri().path(), takes.name()),
        );
        answer
            .headers_mut()
            .insert(header::ALLOW, HeaderValue::from_static(takes.allow()));
        return answer;
    }
    match route {
        Route::Presence => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            presence(office, peer, &body)
        }
        Route::Leave => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            leave(office, peer, &body)
        }
        Route::Buy | Route::Equip => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            shop(office, peer, route, &body)
        }
        Route::Look => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            look(office, peer, &body)
        }
        Route::Chat | Route::ChatWait => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            if route == Route::Chat {
                chat::say(office, peer, &body)
            } else {
                chat::wait(office, &body).await
            }
        }
        Route::Arrange => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            arrange(office, peer, &body)
        }
        Route::RoomBuy | Route::RoomPlace | Route::RoomSwitch => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            room(office, peer, route, &body)
        }
        Route::Roam => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            roam(office, &body)
        }
        Route::Gift => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            gift(office, &body)
        }
        Route::MusicCoin | Route::MusicPlay => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            music(office, route, &body)
        }
        Route::FoosballStart
        | Route::FoosballAccept
        | Route::FoosballLeave
        | Route::FoosballFrame => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            if route == Route::FoosballFrame {
                foosball_frame(office, &body)
            } else {
                foosball_match(office, route, &body)
            }
        }
        Route::Interact => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            chat::interact(office, peer, &body)
        }
        Route::Snowman => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            snowman(office, peer, &body)
        }
        Route::Board => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            whiteboard(office, peer, &body)
        }
        Route::Organization => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            organization_settings(office, peer, &body)
        }
        Route::Health => json_answer(
            StatusCode::OK,
            &json!({ "protocol": PROTOCOL, "ok": true, "version": env!("CARGO_PKG_VERSION") }),
        ),
        Route::AdminPage
        | Route::AdminJson
        | Route::AdminLogin
        | Route::AdminLogout
        | Route::AdminPerson
        | Route::AdminSettings
        | Route::AdminAct
        | Route::AdminRules
        | Route::AdminScene
        | Route::AdminSnowClear
        | Route::AdminMusic
        | Route::AdminSongSave
        | Route::AdminSongRemove
        | Route::AdminSongsReset
        | Route::AdminCampaigns
        | Route::AdminCampaignSwitch
        | Route::AdminCampaignRemove
        | Route::AdminFoosball
        | Route::AdminBoard
        | Route::AdminOrganization
        | Route::AdminPassword => admin_route(office, peer, route, request).await,
    }
}

/// Who asks for an admin page: where from, with which session cookie, under which name.
#[derive(Debug, Clone)]
struct Visitor {
    peer: SocketAddr,
    /// The session token of the request's cookie.
    cookie: Option<String>,
    /// The `Host` the request named.
    host: Option<String>,
}

impl Visitor {
    fn of<B>(peer: SocketAddr, request: &Request<B>) -> Visitor {
        let headers = request.headers();
        Visitor {
            peer,
            cookie: headers
                .get_all(header::COOKIE)
                .iter()
                .find_map(|value| auth::cookie_token(value.as_bytes()))
                .map(str::to_owned),
            host: headers
                .get(header::HOST)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned),
        }
    }
}

/// What a request for an admin page is answered with before the page itself.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Access {
    /// Let in. `csrf` is what this visitor's forms must carry; `session` says whether a password
    /// opened the visit (so there is something to log out of).
    Allowed { csrf: String, session: bool },
    /// A password is set and this request has no open session.
    Login,
    /// No password is set and the request is not this machine's own.
    Forbidden(&'static str),
}

/// Whether a `Host` header names this machine itself: `localhost` or a loopback address, with or
/// without a port.
fn names_this_machine(host: &str) -> bool {
    let name = match host.strip_prefix('[') {
        // "[::1]:7420"
        Some(rest) => rest.split(']').next().unwrap_or_default(),
        None => match host.rsplit_once(':') {
            Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
            _ => host,
        },
    };
    name.eq_ignore_ascii_case("localhost")
        || name
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.to_canonical().is_loopback())
}

/// Two form tokens compared without telling where they differ.
fn same_token(sent: &str, kept: &str) -> bool {
    use subtle::ConstantTimeEq as _;
    !kept.is_empty() && bool::from(sent.as_bytes().ct_eq(kept.as_bytes()))
}

/// `path` with a notice for the page it leads to: `kind` is `ok` or `err`.
fn noticed(path: &str, kind: &str, text: &str) -> String {
    let joint = if path.contains('?') { '&' } else { '?' };
    format!("{path}{joint}{kind}={}", auth::encode_component(text))
}

/// Sends the browser to `to` with a GET, so a reload never sends a form twice.
fn redirect(to: &str) -> Answer {
    let mut answer = answer(
        StatusCode::SEE_OTHER,
        "text/plain; charset=utf-8",
        Vec::new(),
    );
    if let Ok(value) = HeaderValue::from_str(to) {
        answer.headers_mut().insert(header::LOCATION, value);
    }
    answer
}

fn with_cookie(mut answer: Answer, cookie: &str) -> Answer {
    if let Ok(value) = HeaderValue::from_str(cookie) {
        answer.headers_mut().insert(header::SET_COOKIE, value);
    }
    answer
}

/// The admin pages and their forms. Everything but the login needs [`Access::Allowed`], and every
/// form but the login's must carry the visitor's form token.
async fn admin_route<B>(
    office: &Office,
    peer: SocketAddr,
    route: Route,
    request: Request<B>,
) -> Answer
where
    B: Body<Data = Bytes>,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let now = Now::system();
    let visitor = Visitor::of(peer, &request);
    let posted = *request.method() == Method::POST;
    let query = auth::form_fields(request.uri().query().unwrap_or_default().as_bytes());
    if route == Route::AdminLogin {
        return login(office, &visitor, posted, request, now).await;
    }
    let (csrf, session) = match office.access(&visitor, now.ms) {
        Access::Allowed { csrf, session } => (csrf, session),
        Access::Login if route == Route::AdminJson => {
            return error(
                StatusCode::UNAUTHORIZED,
                "log in at /admin/login first; the session cookie opens this",
            )
        }
        Access::Login => return redirect("/admin/login"),
        Access::Forbidden(reason) => return error(StatusCode::FORBIDDEN, reason),
    };
    let mut files = Vec::new();
    let fields = if posted {
        // Only the page of the organization's settings has a form that uploads files.
        let uploads = route == Route::AdminOrganization;
        let boundary = request
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(organization::boundary)
            .filter(|_| uploads)
            .map(str::to_owned);
        let limit = if uploads {
            organization::MAX_UPLOAD
        } else {
            MAX_BODY
        };
        let body = match read_body_within(request, limit).await {
            Ok(body) => body,
            Err(answer) => return answer,
        };
        let fields = match boundary {
            Some(boundary) => {
                let (fields, uploaded) = organization::parts(&body, &boundary);
                files = uploaded;
                fields
            }
            None => auth::form_fields(&body),
        };
        if !same_token(auth::field(&fields, "csrf").unwrap_or_default(), &csrf) {
            warn!(%peer, ?route, "an admin form without its token was refused");
            return error(
                StatusCode::FORBIDDEN,
                "this form is out of date; open the page again",
            );
        }
        fields
    } else {
        Vec::new()
    };
    let tz = jiff::tz::TimeZone::system();
    let notice = Notice::of(&query);
    match route {
        Route::AdminJson => {
            let view = office.state().admin_view(now.ms, now.today);
            json_answer(StatusCode::OK, &view)
        }
        Route::AdminPerson => {
            let id = auth::field(&query, "id").unwrap_or_default();
            let detail = office.state().admin_detail(id, now.ms, now.today);
            match detail {
                Some(detail) => html_answer(
                    StatusCode::OK,
                    admin::person_page(&detail, now.ms, &tz, &csrf, session, &notice),
                ),
                None => redirect(&noticed("/", "err", "Ofis böyle birini tanımıyor.")),
            }
        }
        Route::AdminSettings => {
            let (rules, scene, snowmen) = {
                let mut state = office.state();
                // The snow of a room no longer dressed for the New Year has melted already.
                let theme = scene::theme_on(state.scene().theme, now.today);
                let snowmen = state.snowmen_for(theme).map_or(0, |snowmen| snowmen.len());
                (state.rules().clone(), state.scene().clone(), snowmen)
            };
            let form = match office.secret() {
                None => PasswordForm::Unset,
                Some(secret) if secret.file.is_some() => PasswordForm::Change,
                Some(_) => PasswordForm::Fixed,
            };
            html_answer(
                StatusCode::OK,
                admin::settings_page(
                    &rules,
                    &scene,
                    snowmen,
                    env!("CARGO_PKG_VERSION"),
                    form,
                    &csrf,
                    session,
                    &notice,
                ),
            )
        }
        Route::AdminAct => act(office, peer, &fields, now),
        Route::AdminRules => rules(office, peer, &fields, now),
        Route::AdminScene => set_scene(office, peer, &fields, now),
        Route::AdminSnowClear => melt_snow(office, peer, now),
        Route::AdminMusic => music_songs(office, &query, &csrf, session, &notice, now),
        Route::AdminSongSave | Route::AdminSongRemove | Route::AdminSongsReset => {
            change_songs(office, peer, route, &fields, now)
        }
        Route::AdminCampaigns if posted => {
            save_campaign(office, peer, &fields, &csrf, session, now)
        }
        Route::AdminCampaigns => {
            let find = |name: &str| auth::field(&query, name).unwrap_or_default();
            let mut state = office.state();
            state.begin(now.today);
            let edited = find("edit").parse::<u64>().ok().and_then(|id| {
                let campaign = state.campaigns().iter().find(|kept| kept.id == id)?;
                Some((id, campaign.offer.clone()))
            });
            let (id, offer) = match edited {
                Some((id, offer)) => (Some(id), offer),
                None if find("template") == "newyear" => (None, Offer::new_year()),
                None => (
                    None,
                    Offer {
                        on: true,
                        ..Offer::default()
                    },
                ),
            };
            campaigns_answer(&state, StatusCode::OK, id, &offer, &csrf, session, &notice)
        }
        Route::AdminCampaignSwitch | Route::AdminCampaignRemove => {
            change_campaign(office, peer, route, &fields, now)
        }
        Route::AdminFoosball if posted => set_foosball(office, peer, &fields, now),
        Route::AdminBoard if posted => change_board(office, peer, &fields, now),
        Route::AdminOrganization if posted => {
            change_organization(office, peer, &fields, &files, now)
        }
        Route::AdminOrganization => html_answer(
            StatusCode::OK,
            admin::organization_page(office.state().organization(), &csrf, session, &notice),
        ),
        Route::AdminBoard => {
            let (rules, notes) = office.state().board_admin(now.ms);
            html_answer(
                StatusCode::OK,
                admin::board_page(&rules, &notes, &tz, &csrf, session, &notice),
            )
        }
        Route::AdminFoosball => {
            let state = office.state();
            let mut people: Vec<(String, String)> = state
                .people
                .iter()
                .map(|(id, person)| (id.clone(), person.name.clone()))
                .collect();
            people.sort_by_key(|(id, name)| (name.to_lowercase(), id.clone()));
            let view = FoosballPage {
                rules: &state.foosball.rules,
                people: &people,
                shared: state.foosball.shared,
                coin_price: state.coin_price().0,
                tables: state
                    .room_items
                    .iter()
                    .filter(|thing| thing.item == foosball::TABLE && thing.place.is_some())
                    .count(),
            };
            html_answer(
                StatusCode::OK,
                admin::foosball_page(&view, &csrf, session, &notice),
            )
        }
        Route::AdminPassword => password(office, &visitor, &fields, now).await,
        Route::AdminLogout => {
            if let Some(token) = &visitor.cookie {
                office.sessions.close(token);
            }
            info!(%peer, "the admin logged out");
            with_cookie(redirect("/admin/login"), &auth::clear_cookie())
        }
        // The dashboard, and nothing else is left.
        _ => {
            let view = office.state().admin_view(now.ms, now.today);
            html_answer(
                StatusCode::OK,
                admin::dashboard(&view, &tz, &csrf, session, &notice),
            )
        }
    }
}

/// How long a visitor has to wait before the next password, in whole seconds.
fn wait_seconds(office: &Office, visitor: &Visitor, now: u64) -> u64 {
    office.throttle.wait(visitor.peer.ip(), now).div_ceil(1000)
}

/// `GET /admin/login` shows the form; `POST` checks the password and opens a session. A wrong
/// password counts against the address it came from; after [`auth::TRIES`] of them it waits.
async fn login<B>(
    office: &Office,
    visitor: &Visitor,
    posted: bool,
    request: Request<B>,
    now: Now,
) -> Answer
where
    B: Body<Data = Bytes>,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let peer = visitor.peer;
    let Some(secret) = office.secret() else {
        // Nothing to log in with: the pages are open to this machine and closed to the rest.
        return match office.access(visitor, now.ms) {
            Access::Forbidden(reason) => error(StatusCode::FORBIDDEN, reason),
            _ => redirect("/"),
        };
    };
    if !posted {
        if matches!(office.access(visitor, now.ms), Access::Allowed { .. }) {
            return redirect("/");
        }
        return html_answer(
            StatusCode::OK,
            admin::login_page(false, wait_seconds(office, visitor, now.ms)),
        );
    }
    let wait = wait_seconds(office, visitor, now.ms);
    if wait > 0 {
        let mut answer = html_answer(
            StatusCode::TOO_MANY_REQUESTS,
            admin::login_page(false, wait),
        );
        if let Ok(value) = HeaderValue::from_str(&wait.to_string()) {
            answer.headers_mut().insert(header::RETRY_AFTER, value);
        }
        return answer;
    }
    let body = match read_body(request).await {
        Ok(body) => body,
        Err(answer) => return answer,
    };
    let fields = auth::form_fields(&body);
    let password = auth::field(&fields, "password")
        .unwrap_or_default()
        .to_owned();
    // The hash takes a good part of a second on purpose; never on a thread that serves requests.
    let hash = secret.hash;
    let right = tokio::task::spawn_blocking(move || hash.verify(password.as_bytes()))
        .await
        .unwrap_or(false);
    if !right {
        office.throttle.failed(peer.ip(), now.ms);
        warn!(%peer, "a wrong admin password");
        return html_answer(
            StatusCode::UNAUTHORIZED,
            admin::login_page(true, wait_seconds(office, visitor, now.ms)),
        );
    }
    office.throttle.succeeded(peer.ip());
    match office.sessions.open(now.ms) {
        Ok(token) => {
            info!(%peer, "the admin logged in");
            with_cookie(redirect("/"), &auth::set_cookie(&token))
        }
        Err(reason) => error(StatusCode::INTERNAL_SERVER_ERROR, &reason),
    }
}

/// `POST /admin/act`: does one thing to one person and goes back to their page with what happened.
fn act(office: &Office, peer: SocketAddr, fields: &[(String, String)], now: Now) -> Answer {
    let id = auth::field(fields, "id").unwrap_or_default();
    let page = format!("/admin/person?id={}", auth::encode_component(id));
    let act = match Act::parse(fields) {
        Ok(act) => act,
        Err(reason) => return redirect(&noticed(&page, "err", &reason)),
    };
    let (done, forgot) = {
        let mut state = office.state();
        let done = state.act(id, act, now.ms);
        (done, !state.known_ids().contains(id))
    };
    match done {
        Ok(what) => {
            info!(target = %id, %what, %peer, "admin");
            // Someone forgotten has no page left to go back to, nor has someone with neither tokens
            // nor things whose last computer was.
            let back = if forgot { "/" } else { page.as_str() };
            redirect(&noticed(back, "ok", &what))
        }
        Err(reason) => redirect(&noticed(&page, "err", &reason)),
    }
}

/// `POST /admin/rules`: the daily ceiling and the oldest app that counts (empty means none), and
/// whether what is spent at a computer nobody is at counts (a box that was not ticked means no).
fn rules(office: &Office, peer: SocketAddr, fields: &[(String, String)], now: Now) -> Answer {
    let back = |kind: &str, text: &str| redirect(&noticed("/admin/settings", kind, text));
    let cap = auth::field(fields, "dailyCap").unwrap_or_default().trim();
    let daily_cap = if cap.is_empty() {
        None
    } else {
        match moderation::parse_tokens(cap) {
            Ok(0) => {
                return back(
                    "err",
                    "Günlük tavan sıfır olamaz; tavan istemiyorsanız boş bırakın.",
                )
            }
            Ok(cap) => Some(cap),
            Err(reason) => return back("err", &reason),
        }
    };
    let least = auth::field(fields, "minApp").unwrap_or_default().trim();
    let min_app = if least.is_empty() {
        None
    } else if moderation::version(least).is_none() {
        return back(
            "err",
            &format!("\"{least}\" bir sürüm değil (örnek: 0.84.0)."),
        );
    } else {
        Some(least.to_owned())
    };
    let counts_unattended = auth::field(fields, "countsUnattended") == Some("1");
    let rules = Rules {
        daily_cap,
        min_app,
        counts_unattended,
    }
    .checked();
    info!(daily_cap = ?rules.daily_cap, min_app = ?rules.min_app, counts_unattended, %peer, "admin set the rules");
    office.state().set_rules(rules, now.ms);
    back("ok", "Kurallar kaydedildi.")
}

/// `POST /admin/scene`: the office's theme, its visitor (a name, the days as several `day` fields,
/// the hours `from` and `until`, and once in how many minutes they say something, `talkMinutes`) and
/// whether gifts and the music box are on and everyone may carry the office's things (a box that was
/// not ticked means off). An empty name means
/// no visitor; a form without `talkMinutes`, from a page opened before it, keeps what is set.
fn set_scene(office: &Office, peer: SocketAddr, fields: &[(String, String)], now: Now) -> Answer {
    let back = |kind: &str, text: &str| redirect(&noticed("/admin/settings", kind, text));
    let theme = auth::field(fields, "theme").unwrap_or("auto").trim();
    let Some(theme) = ThemeChoice::parse(theme) else {
        return back("err", "Böyle bir tema yok.");
    };
    let name = auth::field(fields, "visitor").unwrap_or_default().trim();
    if let Some(problem) = scene::name_problem(name) {
        return back("err", problem);
    }
    let mut days = Vec::new();
    for (key, value) in fields {
        if key != "day" {
            continue;
        }
        match value.trim().parse::<u8>() {
            Ok(day) if (1..=7).contains(&day) => days.push(day),
            _ => return back("err", &format!("\"{value}\" bir gün değil.")),
        }
    }
    let hour = |field: &str, word: &str| -> Result<u8, String> {
        let text = auth::field(fields, field).unwrap_or_default().trim();
        text.parse::<u8>()
            .ok()
            .filter(|hour| *hour <= 24)
            .ok_or_else(|| format!("{word} saati 0 ile 24 arasında bir tam sayı olmalı."))
    };
    let (from, until) = match (hour("from", "Geliş"), hour("until", "Gidiş")) {
        (Ok(from), Ok(until)) => (from, until),
        (Err(reason), _) | (_, Err(reason)) => return back("err", &reason),
    };
    if !scene::has_hours(from, until) {
        return back("err", "Geliş saati gidiş saatinden önce olmalı.");
    }
    let talk_minutes = match auth::field(fields, "talkMinutes") {
        None => office.state().scene().visitor.talk_minutes,
        Some(text) => match text.trim().parse::<u16>() {
            Ok(minutes) if minutes <= scene::MAX_TALK_MINUTES => minutes,
            _ => {
                return back(
                    "err",
                    &format!(
                        "Konuşma sıklığı 0 ile {} dakika arasında bir tam sayı olmalı.",
                        scene::MAX_TALK_MINUTES
                    ),
                )
            }
        },
    };
    let gifts = auth::field(fields, "gifts") == Some("1");
    let music = auth::field(fields, "music") == Some("1");
    let carry = auth::field(fields, "carry") == Some("1");
    let scene = Scene {
        theme,
        visitor: VisitorRule {
            name: name.to_owned(),
            days,
            from,
            until,
            talk_minutes,
        },
        gifts,
        music,
        carry,
    }
    .checked();
    info!(theme = scene.theme.code(), visitor = %scene.visitor.name, days = ?scene.visitor.days, from, until, talk_minutes, gifts, music, carry, %peer, "admin set the office's theme, visitor and switches");
    office.state().set_scene(scene, now.ms);
    // Music that was turned off stops at once.
    office.chat().room_changed();
    back(
        "ok",
        "Tema, ziyaretçi, hediyeler, müzik kutusu ve eşya taşıma kaydedildi.",
    )
}

/// `POST /admin/foosball`: whether the table is open (a box that was not ticked means closed), who
/// gets a share of each coin played there (nobody when empty) and how many percent it is.
fn set_foosball(
    office: &Office,
    peer: SocketAddr,
    fields: &[(String, String)],
    now: Now,
) -> Answer {
    let back = |kind: &str, text: &str| redirect(&noticed("/admin/foosball", kind, text));
    let share = auth::field(fields, "share").unwrap_or_default().trim();
    let share = share.trim_start_matches('%').parse::<u8>();
    let Some(share) = share.ok().filter(|share| *share <= 100) else {
        return back("err", "Pay 0 ile 100 arasında bir tam sayı olmalı.");
    };
    let keeper = auth::field(fields, "keeper").unwrap_or_default().trim();
    let on = auth::field(fields, "on") == Some("1");
    let rules = foosball::Rules {
        on,
        share,
        keeper: keeper.to_owned(),
    };
    {
        let mut state = office.state();
        // Someone who left the office keeps the share they had until another is chosen.
        let known = state.people.contains_key(keeper) || state.foosball.rules.keeper == keeper;
        if !keeper.is_empty() && !known {
            drop(state);
            return back("err", "Ofis böyle birini tanımıyor.");
        }
        state.set_foosball(rules, now.ms);
    }
    info!(on, share, %keeper, %peer, "admin set the foosball table");
    // A table that was closed is gone from every room at once.
    office.chat().room_changed();
    back("ok", "Langırt ayarları kaydedildi.")
}

/// `POST /admin/board`, what `do` says: `rules` saves whether one may write (a box that was not ticked
/// means no) and the admin's own words, one a line; `remove` and `keep` settle the note `id`; `wipe`
/// clears every whiteboard.
/// The organization's settings as the admin left them, for an app of someone the office knows.
fn organization_settings(office: &Office, peer: SocketAddr, body: &[u8]) -> Answer {
    // Who asks, and nothing else: the fields of a leave.
    let asked = match protocol::parse_leave(body) {
        Ok(asked) => asked,
        Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
    };
    let state = office.state();
    if !state.knows(&asked.user, &asked.install) {
        return refused(Refusal::UnknownInstall);
    }
    if state.is_banned(&asked.user) {
        return refused(Refusal::Banned);
    }
    debug!(user = %asked.user, install = %asked.install, %peer, "took the organization's settings");
    json_answer(
        StatusCode::OK,
        &json!({
            "protocol": PROTOCOL,
            "version": state.organization_version,
            "organization": state.organization(),
        }),
    )
}

/// What the page of the organization's settings sends: files, the form's values, an agent to remove
/// or everything to forget.
fn change_organization(
    office: &Office,
    peer: SocketAddr,
    fields: &[(String, String)],
    files: &[organization::Upload],
    now: Now,
) -> Answer {
    let what = auth::field(fields, "do").unwrap_or_default();
    let result = {
        let mut state = office.state();
        let old = state.organization().clone();
        let new = match what {
            "upload" => old.with_files(files),
            "save" => old.with_form(fields).map(|new| (new, Vec::new())),
            "remove-agent" => {
                let name = auth::field(fields, "agent").unwrap_or_default();
                let mut new = old;
                new.agents.retain(|agent| agent.name != name);
                Ok((new, Vec::new()))
            }
            "wipe" => Ok((Organization::default(), Vec::new())),
            _ => Err("Böyle bir işlem yok.".to_owned()),
        };
        new.map(|(new, left_out)| (state.set_organization(new, now.ms), left_out))
    };
    let (kind, text) = match result {
        Err(reason) => ("err", reason),
        Ok((changed, left_out)) => {
            let mut text = if changed {
                "Kaydedildi. Uygulamalar yarım dakika içinde alır.".to_owned()
            } else {
                "Değişen bir şey yok.".to_owned()
            };
            if !left_out.is_empty() {
                text.push_str(&format!(" Alınmayanlar: {}.", left_out.join(", ")));
            }
            ("ok", text)
        }
    };
    info!(what, kind, %peer, "admin changed the organization's settings");
    redirect(&noticed("/admin/organization", kind, &text))
}

fn change_board(
    office: &Office,
    peer: SocketAddr,
    fields: &[(String, String)],
    now: Now,
) -> Answer {
    let id = auth::field(fields, "id")
        .and_then(|id| id.trim().parse::<u64>().ok())
        .unwrap_or_default();
    let what = auth::field(fields, "do").unwrap_or_default();
    let (kind, text) = {
        let mut state = office.state();
        match what {
            "rules" => {
                let words = auth::field(fields, "words").unwrap_or_default();
                let rules = board::Rules {
                    on: auth::field(fields, "on") == Some("1"),
                    words: words.lines().map(str::to_owned).collect(),
                };
                state.set_board_rules(rules, now.ms);
                ("ok", "Beyaz tahta ayarları kaydedildi.".to_owned())
            }
            "remove" if state.remove_note(id, now.ms) => ("ok", "Not silindi.".to_owned()),
            "keep" if state.keep_note(id, now.ms) => ("ok", "Not tahtada kaldı.".to_owned()),
            "remove" | "keep" => ("err", "O not artık tahtada değil.".to_owned()),
            "wipe" => match state.wipe_boards(now.ms) {
                0 => ("ok", "Tahtada silinecek not yoktu.".to_owned()),
                wiped => ("ok", format!("Tahta silindi: {wiped} not.")),
            },
            _ => ("err", "Böyle bir işlem yok.".to_owned()),
        }
    };
    info!(what, id, %peer, "admin changed the whiteboard");
    office.chat().room_changed();
    redirect(&noticed("/admin/board", kind, &text))
}

/// `POST /admin/snow/clear`: melts every snowman in the office at once and goes back to the settings
/// with how many melted.
fn melt_snow(office: &Office, peer: SocketAddr, now: Now) -> Answer {
    let melted = office.state().melt_snowmen(now.ms);
    info!(melted, %peer, "admin melted the snowmen");
    office.chat().room_changed();
    let text = if melted == 0 {
        "Eritilecek kardan adam yoktu.".to_owned()
    } else {
        format!("{melted} kardan adam eritildi.")
    };
    redirect(&noticed("/admin/settings", "ok", &text))
}

/// `GET /admin/music`: the songs of the music box. The query's `link`, `title`, `artist` and `length`
/// fill the form, for a song to change or one that was refused.
fn music_songs(
    office: &Office,
    query: &[(String, String)],
    csrf: &str,
    session: bool,
    notice: &Notice,
    now: Now,
) -> Answer {
    let state = office.state();
    let on: Vec<(String, bool)> = state
        .plays
        .iter()
        .filter(|play| play.unfinished(now.ms))
        .map(|play| (play.song.clone(), play.start <= now.ms))
        .collect();
    let view = MusicPage {
        songs: state.songs(),
        changed: state.songs_changed(),
        on: &on,
        open: state.scene().music,
        coin_price: state.coin_price().0,
        form: SONG_FIELDS.map(|name| auth::field(query, name).unwrap_or_default()),
    };
    html_answer(
        StatusCode::OK,
        admin::music_page(&view, csrf, session, notice),
    )
}

/// The fields of the form that adds a song, as [`SongForm::read`] takes them.
const SONG_FIELDS: [&str; 4] = ["link", "title", "artist", "length"];

/// `POST /admin/music/song`, `/admin/music/remove` and `/admin/music/reset`: puts a song in the box or
/// changes the one of the same video, takes one out, or puts the compiled-in list back. A song that was
/// refused goes back into the form, so nothing has to be typed again.
fn change_songs(
    office: &Office,
    peer: SocketAddr,
    route: Route,
    fields: &[(String, String)],
    now: Now,
) -> Answer {
    let back = |kind: &str, text: &str| redirect(&noticed("/admin/music", kind, text));
    if route == Route::AdminSongsReset {
        info!(%peer, "admin put the standard list of songs back");
        office.state().reset_songs(now.ms);
        return back("ok", "Standart liste geri geldi.");
    }
    if route == Route::AdminSongRemove {
        let id = auth::field(fields, "song").unwrap_or_default();
        return match office.state().remove_song(id, now.ms) {
            Some(song) => {
                info!(song = %song.id, %peer, "admin took a song out of the music box");
                back("ok", &format!("{} silindi.", song.title))
            }
            None => back("err", "Bu şarkı kutuda yok."),
        };
    }
    let [link, title, artist, length] =
        SONG_FIELDS.map(|name| auth::field(fields, name).unwrap_or_default());
    let saved = SongForm::read(link, title, artist, length).and_then(|form| {
        let name = form.title.clone();
        let video = form.video.clone();
        let added = office.state().save_song(form, now.ms)?;
        info!(%video, added, %peer, "admin saved a song of the music box");
        Ok((name, added))
    });
    match saved {
        Ok((name, true)) => back("ok", &format!("{name} eklendi.")),
        Ok((name, false)) => back("ok", &format!("{name} güncellendi.")),
        Err(problem) => {
            let mut page = "/admin/music".to_owned();
            for (name, value) in SONG_FIELDS.iter().zip([link, title, artist, length]) {
                let kept: String = value.chars().take(300).collect();
                page = noticed(&page, name, &kept);
            }
            redirect(&noticed(&page, "err", problem))
        }
    }
}

/// The page of the campaigns with `offer` in its form: the campaign `id` to change, or a new one.
fn campaigns_answer(
    state: &State,
    status: StatusCode,
    id: Option<u64>,
    offer: &Offer,
    csrf: &str,
    session: bool,
    notice: &Notice,
) -> Answer {
    html_answer(
        status,
        admin::campaigns_page(state, id, offer, csrf, session, notice),
    )
}

/// `POST /admin/campaigns`: keeps a new campaign, or changes the one `id` names. One that was refused
/// is answered with the page and what was typed still in its form; nothing was done, so sending it
/// again does no harm.
fn save_campaign(
    office: &Office,
    peer: SocketAddr,
    fields: &[(String, String)],
    csrf: &str,
    session: bool,
    now: Now,
) -> Answer {
    let id = auth::field(fields, "id").and_then(|id| id.trim().parse::<u64>().ok());
    let mut state = office.state();
    state.begin(now.today);
    let (offer, problem) = Offer::read(fields, state.catalog());
    let saved = problem.and_then(|()| {
        state
            .save_campaign(id, offer.clone(), now.ms)
            .map_err(str::to_owned)
    });
    match saved {
        Ok(added) => {
            info!(name = %offer.name, added, percent = offer.percent, freebies = offer.freebies.len(), %peer, "admin saved a campaign");
            let done = if added { "eklendi" } else { "güncellendi" };
            redirect(&noticed(
                "/admin/campaigns",
                "ok",
                &format!("{} {done}.", offer.name),
            ))
        }
        Err(problem) => {
            let notice = Notice {
                ok: None,
                err: Some(problem),
            };
            campaigns_answer(
                &state,
                StatusCode::BAD_REQUEST,
                id,
                &offer,
                csrf,
                session,
                &notice,
            )
        }
    }
}

/// `POST /admin/campaigns/switch` (`id`, and `on` as `1` or `0`) and `/admin/campaigns/remove` (`id`).
fn change_campaign(
    office: &Office,
    peer: SocketAddr,
    route: Route,
    fields: &[(String, String)],
    now: Now,
) -> Answer {
    let back = |kind: &str, text: &str| redirect(&noticed("/admin/campaigns", kind, text));
    let id = auth::field(fields, "id")
        .and_then(|id| id.trim().parse::<u64>().ok())
        .unwrap_or_default();
    let mut state = office.state();
    let (name, done) = if route == Route::AdminCampaignRemove {
        (state.remove_campaign(id, now.ms), "silindi")
    } else {
        let on = auth::field(fields, "on") == Some("1");
        let done = if on { "açıldı" } else { "kapatıldı" };
        (state.switch_campaign(id, on, now.ms), done)
    };
    match name {
        Some(name) => {
            info!(id, %name, ?route, %peer, "admin changed a campaign");
            back("ok", &format!("{name} {done}."))
        }
        None => back("err", "Bu kampanya artık yok."),
    }
}

/// `POST /admin/password`: a new password for the one who knows the old. Its salted hash replaces
/// the old one in the password file, every session ends, and this browser gets a new one.
async fn password(
    office: &Office,
    visitor: &Visitor,
    fields: &[(String, String)],
    now: Now,
) -> Answer {
    let back = |kind: &str, text: &str| redirect(&noticed("/admin/settings", kind, text));
    let peer = visitor.peer;
    let Some(secret) = office.secret() else {
        return back(
            "err",
            "Şifre yok; sunucuyu --admin-password-file ile başlatın.",
        );
    };
    let Some(file) = secret.file.clone() else {
        return back(
            "err",
            "Şifre ortam değişkeninden geliyor; buradan değiştirilemez.",
        );
    };
    if office.throttle.wait(peer.ip(), now.ms) > 0 {
        return back(
            "err",
            "Çok fazla yanlış deneme. Biraz sonra yeniden deneyin.",
        );
    }
    let get = |name: &str| auth::field(fields, name).unwrap_or_default().to_owned();
    let (current, new, again) = (get("current"), get("new"), get("again"));
    if new != again {
        return back("err", "Yeni şifrenin iki yazılışı aynı değil.");
    }
    if let Some(problem) = auth::password_problem(&new) {
        return back("err", problem);
    }
    let rounds = office.rounds;
    let kept = secret.hash.clone();
    let made = tokio::task::spawn_blocking(move || {
        if !kept.verify(current.as_bytes()) {
            return Ok(None);
        }
        let hash = PasswordHash::with_iterations(&new, rounds)?;
        auth::write_hash_file(&file, &hash)
            .map_err(|e| format!("Şifre dosyası yazılamadı ({}): {e}", file.display()))?;
        Ok::<_, String>(Some(hash))
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));
    match made {
        Ok(Some(hash)) => {
            {
                let mut admin = office
                    .admin
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if let Some(secret) = admin.as_mut() {
                    secret.hash = hash;
                    secret.replaced = None;
                }
            }
            office.throttle.succeeded(peer.ip());
            office.sessions.close_all();
            office
                .state()
                .note_act("", "Yönetici şifresi değişti.".to_owned(), now.ms);
            info!(%peer, "the admin password was changed; every session ended");
            let done = back("ok", "Şifre değişti. Açık bütün oturumlar kapandı.");
            match office.sessions.open(now.ms) {
                Ok(token) => with_cookie(done, &auth::set_cookie(&token)),
                // The password is changed all the same; the login page takes it from here.
                Err(_) => done,
            }
        }
        Ok(None) => {
            office.throttle.failed(peer.ip(), now.ms);
            warn!(%peer, "a wrong admin password on the password form");
            back("err", "Şimdiki şifre yanlış.")
        }
        Err(reason) => {
            warn!("{reason}");
            back("err", &reason)
        }
    }
}

fn presence(office: &Office, peer: SocketAddr, body: &[u8]) -> Answer {
    let presence = match protocol::parse_presence(body) {
        Ok(presence) => presence,
        Err(reason) => {
            debug!(%peer, "presence refused: {reason}");
            return error(StatusCode::BAD_REQUEST, &reason);
        }
    };
    let now = Now::system();
    let (joined, mut answer, scene, changed) = {
        let mut state = office.state();
        // Someone the admin closed the office to is told so and takes no seat.
        if state.is_banned(&presence.user) {
            drop(state);
            debug!(user = %presence.user, %peer, "presence of someone shut out");
            return refused(Refusal::Banned);
        }
        state.ensure_snapshot(now.today, now.ms);
        let before = state.seen(&presence.user, now.ms);
        let joined = state.presence(&presence, now.ms, now.today);
        let changed = before != state.seen(&presence.user, now.ms);
        let mut answer = state.answer(&presence.user, now.ms);
        // Snow only in the New Year's room; any other melts it.
        let theme = scene::theme_on(state.scene().theme, now.today);
        answer.snowmen = state.snowmen_for(theme);
        answer.plow = state.plow_for(theme, now.ms);
        (joined, answer, state.scene().clone(), changed)
    };
    if changed {
        // Someone came, began or stopped working, went away or came back: everyone sees it at once.
        office.chat().room_changed();
    }
    let mut latest = office.chat().latest(now.ms);
    for row in &mut answer.people {
        row.interaction = latest.remove(&row.id);
    }
    // The theme and the visitor follow the server machine's local calendar and clock.
    answer.theme = scene::theme_on(scene.theme, now.today);
    answer.visitor = scene::visitor_on(&scene.visitor, &jiff::Zoned::now());
    match joined {
        Joined::Person => {
            info!(user = %presence.user, install = %presence.install, %peer, "joined")
        }
        Joined::Install => {
            info!(user = %presence.user, install = %presence.install, %peer, "joined from another install")
        }
        Joined::Known => {}
    }
    debug!(
        user = %presence.user,
        install = %presence.install,
        state = ?presence.state,
        days = presence.usage.len(),
        "presence"
    );
    json_answer(StatusCode::OK, &answer)
}

fn leave(office: &Office, peer: SocketAddr, body: &[u8]) -> Answer {
    let leave = match protocol::parse_leave(body) {
        Ok(leave) => leave,
        Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
    };
    let left = office
        .state()
        .leave(&leave.user, &leave.install, Now::system().ms);
    match left {
        Left::Nothing => {
            debug!(user = %leave.user, install = %leave.install, "leave of an unknown install")
        }
        Left::Install => {
            info!(user = %leave.user, install = %leave.install, %peer, "left from one install")
        }
        Left::Person => {
            info!(user = %leave.user, install = %leave.install, %peer, "left");
            office.chat().room_changed();
        }
    }
    json_answer(StatusCode::OK, &json!({ "protocol": PROTOCOL }))
}

/// Buys an item or puts one on the desk. A refusal answers with its `code`, so a client can say it in
/// the user's words: 403 for an install not in the room, 404 for an unknown item or slot, 409 for
/// the rest; a place on the desk for clothes is a 400 without one.
fn shop(office: &Office, peer: SocketAddr, route: Route, body: &[u8]) -> Answer {
    let (user, install, result) = if route == Route::Buy {
        let buy = match protocol::parse_buy(body) {
            Ok(buy) => buy,
            Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
        };
        let mut state = office.state();
        state.begin(Now::system().today);
        let result = state.buy(&buy).map(|()| {
            let price = state.price_now(&buy.item);
            info!(user = %buy.user, item = %buy.item, price, %peer, "bought");
            state.shop_for(&buy.user)
        });
        (buy.user, buy.install, result)
    } else {
        let equip = match protocol::parse_equip(body) {
            Ok(equip) => equip,
            Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
        };
        let mut state = office.state();
        let result = state.equip(&equip).map(|()| state.shop_for(&equip.user));
        (equip.user, equip.install, result)
    };
    match result {
        Ok(shop) => {
            // What stands on a desk and what a figure wears is seen by everyone.
            office.chat().room_changed();
            json_answer(
                StatusCode::OK,
                &ShopAnswer {
                    protocol: PROTOCOL,
                    shop,
                },
            )
        }
        Err(refusal) => {
            debug!(%user, %install, code = refusal.code(), "shop refused");
            refused(refusal)
        }
    }
}

/// A refusal of the shop, the office's things, a gift or a snowman with its `code` (see
/// [`refused_because`]).
fn refused(refusal: Refusal) -> Answer {
    refused_because(refusal, refusal.reason())
}

/// A refusal with its `code` and `reason`: 403 for an install not in the room, for a thing only an
/// admin may have, for someone the admin shut out or silenced and for gifts or a music box the admin
/// turned off, 404 for an unknown item, slot, thing, person, snowman or song, 429 for gifts or snowman requests too fast or
/// too many in a day, 409 for the rest.
fn refused_because(refusal: Refusal, reason: &str) -> Answer {
    if refusal == Refusal::PlaceOffDesk {
        // A request that cannot be, like a body that cannot be read: 400 without a code.
        return error(StatusCode::BAD_REQUEST, reason);
    }
    let status = match refusal {
        Refusal::UnknownInstall
        | Refusal::AdminOnly
        | Refusal::NotForSale
        | Refusal::Muted
        | Refusal::Banned
        | Refusal::GiftsOff
        | Refusal::BoardOff
        | Refusal::MusicOff
        | Refusal::FoosballOff => StatusCode::FORBIDDEN,
        Refusal::UnknownItem
        | Refusal::UnknownSlot
        | Refusal::UnknownThing
        | Refusal::UnknownPerson
        | Refusal::UnknownSnowman
        | Refusal::UnknownSong
        | Refusal::NoTable
        | Refusal::NoBoard
        | Refusal::UnknownNote
        | Refusal::UnknownMatch => StatusCode::NOT_FOUND,
        Refusal::TooFast | Refusal::GiftLimit => StatusCode::TOO_MANY_REQUESTS,
        Refusal::PlaceOffDesk => StatusCode::BAD_REQUEST,
        Refusal::WrongSlot
        | Refusal::WrongArea
        | Refusal::Owned
        | Refusal::NotOwned
        | Refusal::NotEnough
        | Refusal::NotYours
        | Refusal::RoomFull
        | Refusal::TooMany
        | Refusal::TooManyCopies
        | Refusal::TooManyPlaces
        | Refusal::SelfGift
        | Refusal::NotHere
        | Refusal::AlreadySent
        | Refusal::DeskFull
        | Refusal::SnowFull
        | Refusal::TooTall
        | Refusal::NoSnow
        | Refusal::NoCoin
        | Refusal::SongWaiting
        | Refusal::MusicFull
        | Refusal::TooManySongs
        | Refusal::TableBusy
        | Refusal::Playing
        | Refusal::TheyPlay
        | Refusal::SelfMatch
        | Refusal::Carried
        | Refusal::PlowBusy
        | Refusal::BoardFull
        | Refusal::TooManyNotes
        | Refusal::BadWords
        | Refusal::NoSwitch => StatusCode::CONFLICT,
    };
    json_answer(
        status,
        &json!({ "protocol": PROTOCOL, "error": reason, "code": refusal.code() }),
    )
}

/// Buys a thing for the office, moves one or turns one on or off. A refusal answers as the shop's do;
/// `notYours` (409) is a thing only its buyer may move or put away, `carried` (409) one in someone
/// else's hands, `noSwitch` (409) one that is not turned on and off, `unknownThing` (404) an id no
/// thing has, `tooFast` (429) too many of others' things handled in a minute.
fn room(office: &Office, peer: SocketAddr, route: Route, body: &[u8]) -> Answer {
    let (user, install, result) = if route == Route::RoomBuy {
        let buy = match protocol::parse_room_buy(body) {
            Ok(buy) => buy,
            Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
        };
        let mut state = office.state();
        state.begin(Now::system().today);
        let result = state.room_buy(&buy).map(|id| {
            let price = state.price_now(&buy.item);
            info!(user = %buy.user, item = %buy.item, id, price, %peer, "bought for the office");
            (
                state.shop_for(&buy.user),
                state.room_items_for(&buy.user),
                Some(id),
            )
        });
        (buy.user, buy.install, result)
    } else if route == Route::RoomSwitch {
        let switch = match roam::parse_room_switch(body) {
            Ok(switch) => switch,
            Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
        };
        let mut state = office.state();
        let result = state.room_switch(&switch, Now::system().ms).map(|()| {
            debug!(user = %switch.user, id = switch.id, on = switch.on, %peer, "switched in the office");
            (state.shop_for(&switch.user), state.room_items_for(&switch.user), None)
        });
        (switch.user, switch.install, result)
    } else {
        let place = match protocol::parse_room_place(body) {
            Ok(place) => place,
            Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
        };
        let mut state = office.state();
        let result = state.room_place(&place, Now::system().ms).map(|()| {
            debug!(user = %place.user, id = place.id, away = place.place.is_none(), %peer, "placed in the office");
            (state.shop_for(&place.user), state.room_items_for(&place.user), None)
        });
        (place.user, place.install, result)
    };
    match result {
        Ok((shop, room_items, bought)) => {
            // Everyone sees it stand or shine there, so their apps learn of it now.
            office.chat().room_changed();
            json_answer(
                StatusCode::OK,
                &RoomAnswer {
                    protocol: PROTOCOL,
                    shop,
                    room_items,
                    bought,
                },
            )
        }
        Err(refusal) => {
            debug!(%user, %install, code = refusal.code(), "office thing refused");
            refused_because(refusal, roam::reason(refusal))
        }
    }
}

/// Takes in where the caller's figure walks and answers with everyone who walks about. Asked several
/// times a second, so nothing is logged; every app is told at once when someone gets up or sits down.
/// A refusal is 403 `unknownInstall` or `banned`.
fn roam(office: &Office, body: &[u8]) -> Answer {
    let asked = match roam::parse_roam(body) {
        Ok(asked) => asked,
        Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
    };
    let result = office.state().roam(&asked, Now::system().ms);
    match result {
        Ok((answer, changed)) => {
            if changed {
                office.chat().room_changed();
            }
            json_answer(StatusCode::OK, &answer)
        }
        Err(refusal) => refused_because(refusal, roam::reason(refusal)),
    }
}

/// Sends a gift to someone at their desk. A refusal answers as the shop's do (see [`refused`]): 403
/// `giftsOff` while the admin turned gifts off, 404 `unknownPerson` for an id the office does not
/// know, 409 `selfGift`, `notHere`, `alreadySent`, `deskFull` or `notEnough`, 429 `tooFast` or
/// `giftLimit`.
fn gift(office: &Office, body: &[u8]) -> Answer {
    let request = match protocol::parse_gift(body) {
        Ok(request) => request,
        Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
    };
    let now = Now::system();
    let result = {
        let mut state = office.state();
        state.begin(now.today);
        state.gift(&request, now.ms).map(|gift| {
            let price = state.price_now(&gift.item);
            info!(user = %request.user, to = %request.to, item = %gift.item, id = gift.id, price, "sent a gift");
            GiftAnswer {
                protocol: PROTOCOL,
                shop: state.shop_for(&request.user),
                gifts: state.gifts_at(now.ms),
                gift,
            }
        })
    };
    match result {
        Ok(answer) => {
            office.chat().room_changed();
            json_answer(StatusCode::OK, &answer)
        }
        Err(refusal) => {
            debug!(user = %request.user, install = %request.install, code = refusal.code(), "gift refused");
            refused(refusal)
        }
    }
}

/// Sells the caller a coin (the music box and the foosball table take the same), or puts a song on for one. A refusal answers as the
/// shop's do (see [`refused`]): 403 `musicOff` while the admin turned the box off, 404 `unknownSong`,
/// 409 `notEnough` for a coin, and `noCoin`, `songWaiting`, `musicFull` or `tooManySongs` for a song.
fn music(office: &Office, route: Route, body: &[u8]) -> Answer {
    let Now { ms: now, today } = Now::system();
    let (user, result) = if route == Route::MusicCoin {
        let buy = match protocol::parse_music_coin(body) {
            Ok(buy) => buy,
            Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
        };
        let mut state = office.state();
        state.begin(today);
        let result = state.buy_coin(&buy).map(|()| {
            info!(user = %buy.user, "bought a coin");
            state.music_answer(&buy.user, now)
        });
        (buy.user, result)
    } else {
        let play = match protocol::parse_music_play(body) {
            Ok(play) => play,
            Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
        };
        let mut state = office.state();
        let result = state.play_song(&play, now).map(|put_on| {
            info!(user = %play.user, song = %put_on.song, id = put_on.id, "put a song on");
            state.music_answer(&play.user, now)
        });
        (play.user, result)
    };
    match result {
        Ok(answer) => {
            if route == Route::MusicPlay {
                // Everyone hears it from its start, so their apps learn of it now.
                office.chat().room_changed();
            }
            json_answer(StatusCode::OK, &answer)
        }
        Err(refusal) => {
            debug!(%user, code = refusal.code(), "music refused");
            refused(refusal)
        }
    }
}

/// Starts a match, says yes to one, or leaves one. A refusal answers as the shop's do (see
/// [`refused_because`]): 403 `foosballOff` while the admin closed the table, 404 `noTable`,
/// `unknownPerson` or `unknownMatch`, 409 `tableBusy`, `playing`, `theyPlay`, `selfMatch`, `notHere` or
/// `noCoin`, 429 `tooFast`.
fn foosball_match(office: &Office, route: Route, body: &[u8]) -> Answer {
    let now = Now::system().ms;
    let (user, result) = if route == Route::FoosballStart {
        let start = match foosball::parse_start(body) {
            Ok(start) => start,
            Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
        };
        let mut state = office.state();
        let result = state.start_foosball(&start, now).map(|game| {
            info!(user = %start.user, to = ?start.to, id = game.id, "foosball: started");
            state.foosball_answer(&start.user, game, now)
        });
        (start.user, result)
    } else {
        let named = match foosball::parse_named(body) {
            Ok(named) => named,
            Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
        };
        let mut state = office.state();
        let result = if route == Route::FoosballAccept {
            state.accept_foosball(&named, now)
        } else {
            state.leave_foosball(&named, now)
        };
        let result = result.map(|game| {
            info!(user = %named.user, id = game.id, stage = ?game.stage, end = ?game.end, "foosball");
            state.foosball_answer(&named.user, game, now)
        });
        (named.user, result)
    };
    match result {
        Ok(answer) => {
            // The one invited, the one who invited and everyone who sees the table learn of it now.
            office.chat().room_changed();
            json_answer(StatusCode::OK, &answer)
        }
        Err(refusal) => {
            debug!(%user, code = refusal.code(), "foosball refused");
            refused_because(refusal, foosball::reason(refusal))
        }
    }
}

/// Takes the caller's newest frame of a match and answers with the other side's. Asked many times a
/// second while a match runs, so nothing is logged but a match that ends.
fn foosball_frame(office: &Office, body: &[u8]) -> Answer {
    let said = match foosball::parse_exchange(body) {
        Ok(said) => said,
        Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
    };
    let result = office.state().exchange_foosball(&said, Now::system().ms);
    match result {
        Ok(answer) => {
            if said.over && answer.game.by == said.user && answer.game.end.is_some() {
                info!(id = answer.game.id, score = ?answer.game.score, winner = ?answer.game.winner, "foosball: over");
                office.chat().room_changed();
            }
            json_answer(StatusCode::OK, &answer)
        }
        Err(refusal) => refused_because(refusal, foosball::reason(refusal)),
    }
}

/// Rolls a snowball, moves a snowman, stacks one on another or dresses one, and answers with every
/// snowman. A refusal answers as the shop's do (see [`refused_because`]): 403 `unknownInstall` or
/// `banned`, 404 `unknownSnowman`, 409 `noSnow` while the room is not dressed for the New Year,
/// `tooTall` or `snowFull`, 429 `tooFast`.
fn snowman(office: &Office, peer: SocketAddr, body: &[u8]) -> Answer {
    let build = match snow::parse_snowman(body) {
        Ok(build) => build,
        Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
    };
    let now = Now::system();
    let result = {
        let mut state = office.state();
        let theme = scene::theme_on(state.scene().theme, now.today);
        state
            .build_snowman(&build, theme, now.ms)
            .map(|snowmen| (snowmen, state.plow_for(theme, now.ms)))
    };
    match result {
        Ok((snowmen, plow)) => {
            // Everyone sees the snowman, or the plough set off, at once.
            office.chat().room_changed();
            debug!(user = %build.user, action = build.action.name(), %peer, "snowman");
            json_answer(
                StatusCode::OK,
                &json!({ "protocol": PROTOCOL, "snowmen": snowmen, "plow": plow }),
            )
        }
        Err(refusal) => {
            debug!(user = %build.user, install = %build.install, code = refusal.code(), "snowman refused");
            refused_because(refusal, snow::reason(refusal))
        }
    }
}

/// Writes a note on a whiteboard, wipes one off or reports one, and answers with the whiteboards as the
/// caller sees them. A refusal answers as the shop's do (see [`refused_because`]): 403
/// `unknownInstall`, `banned`, `muted` or `boardOff`, 404 `noBoard` or `unknownNote`, 409 `notYours`,
/// `badWords`, `tooManyNotes` or `boardFull`, 429 `tooFast`.
fn whiteboard(office: &Office, peer: SocketAddr, body: &[u8]) -> Answer {
    let asked = match board::parse_board(body) {
        Ok(asked) => asked,
        Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
    };
    let now = Now::system().ms;
    let result = {
        let mut state = office.state();
        state
            .use_board(&asked, now)
            .map(|()| state.board_for(&asked.user, now))
    };
    match result {
        Ok(view) => {
            // Everyone looking at the whiteboard reads it at once.
            office.chat().room_changed();
            debug!(user = %asked.user, action = asked.action.name(), %peer, "whiteboard");
            json_answer(
                StatusCode::OK,
                &json!({ "protocol": PROTOCOL, "board": view }),
            )
        }
        Err(refusal) => {
            debug!(user = %asked.user, install = %asked.install, code = refusal.code(), "whiteboard refused");
            refused_because(refusal, board::reason(refusal))
        }
    }
}

/// Keeps the caller's look. The one refusal is an install not in the room (403, `unknownInstall`).
fn look(office: &Office, peer: SocketAddr, body: &[u8]) -> Answer {
    let update = match protocol::parse_look(body) {
        Ok(update) => update,
        Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
    };
    let result = {
        let mut state = office.state();
        state
            .update_look(&update)
            .map(|()| state.look_of(&update.user))
    };
    match result {
        Ok(look) => {
            debug!(user = %update.user, choices = look.len(), %peer, "look");
            office.chat().room_changed();
            json_answer(
                StatusCode::OK,
                &LookAnswer {
                    protocol: PROTOCOL,
                    look,
                },
            )
        }
        Err(refusal) => json_answer(
            StatusCode::FORBIDDEN,
            &json!({ "protocol": PROTOCOL, "error": refusal.reason(), "code": refusal.code() }),
        ),
    }
}

/// Keeps where the caller put the things on their desk. A refusal is an install not in the room (403,
/// `unknownInstall`, as for a look) or a slot the shop does not sell for (404, `unknownSlot`).
fn arrange(office: &Office, peer: SocketAddr, body: &[u8]) -> Answer {
    let request = match protocol::parse_arrange(body) {
        Ok(request) => request,
        Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
    };
    let result = {
        let mut state = office.state();
        state
            .arrange(&request)
            .map(|()| state.arrangement_of(&request.user))
    };
    match result {
        Ok(arrangement) => {
            debug!(user = %request.user, slots = arrangement.len(), %peer, "arranged");
            office.chat().room_changed();
            json_answer(
                StatusCode::OK,
                &ArrangeAnswer {
                    protocol: PROTOCOL,
                    arrangement,
                },
            )
        }
        Err(refusal) => {
            let status = if refusal == Refusal::UnknownInstall {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::NOT_FOUND
            };
            json_answer(
                status,
                &json!({ "protocol": PROTOCOL, "error": refusal.reason(), "code": refusal.code() }),
            )
        }
    }
}

/// The body of every request but the admin's upload: [`read_body_within`] `MAX_BODY`.
async fn read_body<B>(request: Request<B>) -> Result<Bytes, Answer>
where
    B: Body<Data = Bytes>,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    read_body_within(request, MAX_BODY).await
}

/// Reads a whole body of at most `most` bytes within `BODY_TIMEOUT`. A body announced larger is
/// refused before a byte of it is read.
async fn read_body_within<B>(request: Request<B>, most: usize) -> Result<Bytes, Answer>
where
    B: Body<Data = Bytes>,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let announced = request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    if announced.is_some_and(|length| length > most as u64) {
        return Err(too_large(most));
    }
    let limited = Limited::new(request.into_body(), most);
    match tokio::time::timeout(BODY_TIMEOUT, limited.collect()).await {
        Err(_) => Err(error(StatusCode::REQUEST_TIMEOUT, "the body took too long")),
        Ok(Ok(collected)) => Ok(collected.to_bytes()),
        Ok(Err(e)) if e.downcast_ref::<LengthLimitError>().is_some() => Err(too_large(most)),
        Ok(Err(e)) => Err(error(
            StatusCode::BAD_REQUEST,
            &format!("the body could not be read: {e}"),
        )),
    }
}

fn too_large(most: usize) -> Answer {
    error(
        StatusCode::PAYLOAD_TOO_LARGE,
        &format!("the body is larger than {most} bytes"),
    )
}

pub(crate) fn error(status: StatusCode, reason: &str) -> Answer {
    json_answer(status, &json!({ "protocol": PROTOCOL, "error": reason }))
}

pub(crate) fn json_answer(status: StatusCode, value: &impl Serialize) -> Answer {
    let body = serde_json::to_vec(value).unwrap_or_default();
    answer(status, "application/json", body)
}

/// What a page of the admin may do: draw with its own inline style and send its forms back here.
/// No script, no picture, no frame, nothing from or to another site.
pub const PAGE_POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";

fn html_answer(status: StatusCode, page: String) -> Answer {
    let mut answer = answer(status, "text/html; charset=utf-8", page.into_bytes());
    let headers = answer.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(PAGE_POLICY),
    );
    // An address of these pages holds a person's id; it goes to no other site.
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    answer
}

/// Every answer is never cached (the room changes every few seconds) and never sniffed.
fn answer(status: StatusCode, content_type: &'static str, body: Vec<u8>) -> Answer {
    let mut answer = Response::new(Full::new(Bytes::from(body)));
    *answer.status_mut() = status;
    let headers = answer.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(body: Vec<u8>, content_length: Option<&str>) -> Request<Full<Bytes>> {
        let mut builder = Request::post("/v1/presence");
        if let Some(length) = content_length {
            builder = builder.header(header::CONTENT_LENGTH, length);
        }
        builder.body(Full::new(Bytes::from(body))).unwrap()
    }

    #[tokio::test]
    async fn a_body_within_the_limit_is_read_whole() {
        let body = vec![b'x'; MAX_BODY];
        let read = read_body(request(body.clone(), None)).await.unwrap();
        assert_eq!(read.len(), body.len());
    }

    #[tokio::test]
    async fn a_body_over_the_limit_is_refused_with_413() {
        let streamed = read_body(request(vec![b'x'; MAX_BODY + 1], None)).await;
        assert_eq!(
            streamed.unwrap_err().status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
        let announced = read_body(request(Vec::new(), Some("70000"))).await;
        assert_eq!(
            announced.unwrap_err().status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
    }

    #[test]
    fn every_answer_carries_the_safety_headers() {
        let answer = error(StatusCode::NOT_FOUND, "no");
        assert_eq!(answer.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(answer.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(answer.headers()[header::CONTENT_TYPE], "application/json");
        let page = html_answer(StatusCode::OK, String::new());
        assert_eq!(
            page.headers()[header::CONTENT_SECURITY_POLICY],
            "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'"
        );
        assert_eq!(page.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(page.headers()[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(page.headers()[header::X_FRAME_OPTIONS], "DENY");
    }

    #[test]
    fn a_host_names_this_machine_only_as_localhost_or_a_loopback_address() {
        for host in [
            "localhost",
            "LOCALHOST:7420",
            "127.0.0.1",
            "127.0.0.1:7420",
            "127.8.9.1:80",
            "[::1]",
            "[::1]:7420",
        ] {
            assert!(names_this_machine(host), "{host}");
        }
        for host in [
            "",
            "office.example.com",
            "office.example.com:7420",
            "localhost.example.com",
            "192.168.1.5:7420",
            "[2001:db8::1]:7420",
            "127.0.0.1.example.com",
        ] {
            assert!(!names_this_machine(host), "{host}");
        }
    }

    #[test]
    fn a_notice_rides_in_the_address_escaped() {
        assert_eq!(noticed("/", "ok", "Oldu."), "/?ok=Oldu.");
        assert_eq!(
            noticed("/admin/person?id=a%20b", "err", "ş & <b>"),
            "/admin/person?id=a%20b&err=%C5%9F%20%26%20%3Cb%3E"
        );
        let answer = redirect(&noticed("/", "ok", "Tamam, oldu"));
        assert_eq!(answer.status(), StatusCode::SEE_OTHER);
        assert_eq!(answer.headers()[header::LOCATION], "/?ok=Tamam%2C%20oldu");
    }

    #[test]
    fn form_tokens_are_compared_whole() {
        assert!(same_token("abc", "abc"));
        assert!(!same_token("abd", "abc"));
        assert!(!same_token("ab", "abc"));
        assert!(!same_token("", ""), "no token is never a right token");
    }

    fn visitor(peer: &str, host: Option<&str>, cookie: Option<&str>) -> Visitor {
        Visitor {
            peer: peer.parse().unwrap(),
            cookie: cookie.map(str::to_owned),
            host: host.map(str::to_owned),
        }
    }

    #[test]
    fn without_a_password_only_this_machine_under_its_own_name_gets_in() {
        let data = tempfile::tempdir().unwrap();
        let office = Office::open(data.path(), None).unwrap();
        let local = office.access(&visitor("127.0.0.1:5000", Some("127.0.0.1:7420"), None), 1);
        assert_eq!(
            local,
            Access::Allowed {
                csrf: office.local_csrf.clone(),
                session: false
            }
        );
        assert_eq!(office.local_csrf.len(), 32);
        // An IPv4 peer on an IPv6 socket is still this machine.
        assert!(matches!(
            office.access(
                &visitor("[::ffff:127.0.0.1]:5000", Some("localhost:7420"), None),
                1
            ),
            Access::Allowed { .. }
        ));
        assert!(matches!(
            office.access(
                &visitor("192.168.1.9:5000", Some("127.0.0.1:7420"), None),
                1
            ),
            Access::Forbidden(_)
        ));
        // Another site's name pointed at this machine.
        assert!(matches!(
            office.access(
                &visitor("127.0.0.1:5000", Some("evil.example.com:7420"), None),
                1
            ),
            Access::Forbidden(_)
        ));
        assert!(matches!(
            office.access(&visitor("127.0.0.1:5000", None, None), 1),
            Access::Forbidden(_)
        ));
    }

    #[test]
    fn with_a_password_only_a_session_gets_in_from_this_machine_too() {
        let data = tempfile::tempdir().unwrap();
        let secret = AdminSecret {
            hash: PasswordHash::with_iterations("s3cret-pass", 1_000).unwrap(),
            file: None,
            replaced: None,
        };
        let office = Office::open(data.path(), Some(secret)).unwrap();
        let local = visitor("127.0.0.1:5000", Some("127.0.0.1:7420"), None);
        assert_eq!(office.access(&local, 1), Access::Login);
        let token = office.sessions.open(1).unwrap();
        let far = visitor(
            "10.0.0.7:5000",
            Some("office.example.com:7420"),
            Some(&token),
        );
        let Access::Allowed { csrf, session } = office.access(&far, 2) else {
            panic!("a session opens the pages from anywhere");
        };
        assert!(session);
        assert_ne!(csrf, office.local_csrf, "a session has a token of its own");
        let wrong = visitor(
            "10.0.0.7:5000",
            Some("office.example.com:7420"),
            Some("nope"),
        );
        assert_eq!(office.access(&wrong, 2), Access::Login);
        assert_eq!(
            office.access(&far, 2 + auth::SESSION_MS + 1),
            Access::Login,
            "a session ends"
        );
    }
}
