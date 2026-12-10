//! The HTTP side: one hyper HTTP/1.1 connection task per client, the routes of `/v1` (the room, the
//! shop, looks, the office's things and interactions) and the admin page, and the background work (saving `office.json`, making the day's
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
use hyper::body::{Body, Incoming};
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

use crate::admin::{self, Decision};
use crate::catalog::Catalog;
use crate::chat::{self, Chat};
use crate::protocol::{self, MAX_BODY, PROTOCOL};
use crate::state::{ArrangeAnswer, RoomAnswer};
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

/// The running office: its state, where it is saved and the admin password.
pub struct Office {
    state: Mutex<State>,
    file: PathBuf,
    /// The change count last written; held across a write so two writes never overlap.
    saved: tokio::sync::Mutex<u64>,
    admin_password: Option<String>,
    /// In memory only, never saved.
    chat: Chat,
}

impl Office {
    /// Reads `office.json` in `data` (made when missing), makes the snapshot if it is missing or
    /// old, and seats everyone a file from before seats left without one. A file that cannot be read
    /// is an error, never an empty start.
    pub fn open(data: &std::path::Path, admin_password: Option<String>) -> Result<Office, String> {
        let mut state = store::load(data)?;
        let now = Now::system();
        state.ensure_snapshot(now.today, now.ms);
        state.seat_everyone(now.ms);
        Ok(Office {
            state: Mutex::new(state),
            file: store::file_path(data),
            saved: tokio::sync::Mutex::new(0),
            admin_password,
            chat: Chat::new(now.ms, chat::HOLD),
        })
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
        self.admin_password.is_some()
    }

    /// Writes `office.json` when anything changed since the last write.
    pub async fn save(&self) -> Result<(), String> {
        let mut saved = self.saved.lock().await;
        let (bytes, changes) = {
            let state = self.state();
            if state.changes() == *saved {
                return Ok(());
            }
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
    Interact,
    Health,
    AdminPage,
    AdminJson,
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
            "/v1/interact" => Some(Route::Interact),
            "/v1/health" => Some(Route::Health),
            "/" => Some(Route::AdminPage),
            "/admin.json" => Some(Route::AdminJson),
            _ => None,
        }
    }

    fn method(self) -> Method {
        match self {
            Route::Presence | Route::Leave | Route::Buy | Route::Equip | Route::Look => {
                Method::POST
            }
            Route::Chat | Route::ChatWait => Method::POST,
            Route::Arrange | Route::RoomBuy | Route::RoomPlace | Route::Interact => Method::POST,
            Route::Health | Route::AdminPage | Route::AdminJson => Method::GET,
        }
    }
}

pub(crate) type Answer = Response<Full<Bytes>>;

/// Answers one request.
pub async fn route(office: &Office, peer: SocketAddr, request: Request<Incoming>) -> Answer {
    let Some(route) = Route::find(request.uri().path()) else {
        return error(StatusCode::NOT_FOUND, "no such path");
    };
    let method = request.method();
    // HEAD is a GET without its body; hyper leaves the body out of the answer.
    let allowed =
        *method == route.method() || (route.method() == Method::GET && method == Method::HEAD);
    if !allowed {
        let mut answer = error(
            StatusCode::METHOD_NOT_ALLOWED,
            &format!("{} takes {}", request.uri().path(), route.method()),
        );
        let allow = if route.method() == Method::GET {
            "GET, HEAD"
        } else {
            "POST"
        };
        answer
            .headers_mut()
            .insert(header::ALLOW, HeaderValue::from_static(allow));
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
        Route::RoomBuy | Route::RoomPlace => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            room(office, peer, route, &body)
        }
        Route::Interact => {
            let body = match read_body(request).await {
                Ok(body) => body,
                Err(answer) => return answer,
            };
            chat::interact(office, peer, &body)
        }
        Route::Health => json_answer(
            StatusCode::OK,
            &json!({ "protocol": PROTOCOL, "ok": true, "version": env!("CARGO_PKG_VERSION") }),
        ),
        Route::AdminPage | Route::AdminJson => {
            let authorization = request
                .headers()
                .get(header::AUTHORIZATION)
                .map(HeaderValue::as_bytes);
            match admin::decide(office.admin_password.as_deref(), peer.ip(), authorization) {
                Decision::Allow => {}
                Decision::Unauthorized => {
                    let mut answer =
                        error(StatusCode::UNAUTHORIZED, "the admin password is needed");
                    answer.headers_mut().insert(
                        header::WWW_AUTHENTICATE,
                        HeaderValue::from_static("Basic realm=\"AI Bridge office\""),
                    );
                    return answer;
                }
                Decision::Forbidden => {
                    return error(
                        StatusCode::FORBIDDEN,
                        "without an admin password the admin page opens only on the server machine",
                    )
                }
            }
            let now = Now::system();
            let view = office.state().admin_view(now.ms, now.today);
            if route == Route::AdminJson {
                json_answer(StatusCode::OK, &view)
            } else {
                html_answer(admin::render(&view, &jiff::tz::TimeZone::system()))
            }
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
    let (joined, mut answer) = {
        let mut state = office.state();
        state.ensure_snapshot(now.today, now.ms);
        let joined = state.presence(&presence, now.ms, now.today);
        (joined, state.answer(&presence.user, now.ms))
    };
    let mut latest = office.chat().latest(now.ms);
    for row in &mut answer.people {
        row.interaction = latest.remove(&row.id);
    }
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
        Left::Person => info!(user = %leave.user, install = %leave.install, %peer, "left"),
    }
    json_answer(StatusCode::OK, &json!({ "protocol": PROTOCOL }))
}

/// Buys an item or puts one on the desk. A refusal answers with its `code`, so a client can say it in
/// the user's words: 403 for an install not in the room, 404 for an unknown item or slot, 409 for
/// the rest.
fn shop(office: &Office, peer: SocketAddr, route: Route, body: &[u8]) -> Answer {
    let (user, install, result) = if route == Route::Buy {
        let buy = match protocol::parse_buy(body) {
            Ok(buy) => buy,
            Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
        };
        let mut state = office.state();
        let result = state.buy(&buy).map(|()| {
            let price = state.catalog().item(&buy.item).map_or(0, |item| item.price);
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
        Ok(shop) => json_answer(
            StatusCode::OK,
            &ShopAnswer {
                protocol: PROTOCOL,
                shop,
            },
        ),
        Err(refusal) => {
            debug!(%user, %install, code = refusal.code(), "shop refused");
            refused(refusal)
        }
    }
}

/// A refusal of the shop or the office's things with its `code`: 403 for an install not in the
/// room, 404 for an unknown item, slot or thing, 409 for the rest.
fn refused(refusal: Refusal) -> Answer {
    let status = match refusal {
        Refusal::UnknownInstall => StatusCode::FORBIDDEN,
        Refusal::UnknownItem | Refusal::UnknownSlot | Refusal::UnknownThing => {
            StatusCode::NOT_FOUND
        }
        Refusal::WrongSlot
        | Refusal::WrongArea
        | Refusal::Owned
        | Refusal::NotOwned
        | Refusal::NotEnough
        | Refusal::NotYours
        | Refusal::RoomFull
        | Refusal::TooMany => StatusCode::CONFLICT,
    };
    json_answer(
        status,
        &json!({ "protocol": PROTOCOL, "error": refusal.reason(), "code": refusal.code() }),
    )
}

/// Buys a thing for the office or moves one. A refusal answers as the shop's do; `notYours` (409) is
/// a thing someone else bought, `unknownThing` (404) an id no thing has.
fn room(office: &Office, peer: SocketAddr, route: Route, body: &[u8]) -> Answer {
    let (user, install, result) = if route == Route::RoomBuy {
        let buy = match protocol::parse_room_buy(body) {
            Ok(buy) => buy,
            Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
        };
        let mut state = office.state();
        let result = state.room_buy(&buy).map(|id| {
            let price = state.catalog().item(&buy.item).map_or(0, |item| item.price);
            info!(user = %buy.user, item = %buy.item, id, price, %peer, "bought for the office");
            (
                state.shop_for(&buy.user),
                state.room_items_for(&buy.user),
                Some(id),
            )
        });
        (buy.user, buy.install, result)
    } else {
        let place = match protocol::parse_room_place(body) {
            Ok(place) => place,
            Err(reason) => return error(StatusCode::BAD_REQUEST, &reason),
        };
        let mut state = office.state();
        let result = state.room_place(&place).map(|()| {
            debug!(user = %place.user, id = place.id, away = place.place.is_none(), %peer, "placed in the office");
            (state.shop_for(&place.user), state.room_items_for(&place.user), None)
        });
        (place.user, place.install, result)
    };
    match result {
        Ok((shop, room_items, bought)) => json_answer(
            StatusCode::OK,
            &RoomAnswer {
                protocol: PROTOCOL,
                shop,
                room_items,
                bought,
            },
        ),
        Err(refusal) => {
            debug!(%user, %install, code = refusal.code(), "office thing refused");
            refused(refusal)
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

/// Reads a whole body of at most `MAX_BODY` bytes within `BODY_TIMEOUT`. A body announced larger is
/// refused before a byte of it is read.
async fn read_body<B>(request: Request<B>) -> Result<Bytes, Answer>
where
    B: Body<Data = Bytes>,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let announced = request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    if announced.is_some_and(|length| length > MAX_BODY as u64) {
        return Err(too_large());
    }
    let limited = Limited::new(request.into_body(), MAX_BODY);
    match tokio::time::timeout(BODY_TIMEOUT, limited.collect()).await {
        Err(_) => Err(error(StatusCode::REQUEST_TIMEOUT, "the body took too long")),
        Ok(Ok(collected)) => Ok(collected.to_bytes()),
        Ok(Err(e)) if e.downcast_ref::<LengthLimitError>().is_some() => Err(too_large()),
        Ok(Err(e)) => Err(error(
            StatusCode::BAD_REQUEST,
            &format!("the body could not be read: {e}"),
        )),
    }
}

fn too_large() -> Answer {
    error(
        StatusCode::PAYLOAD_TOO_LARGE,
        &format!("the body is larger than {MAX_BODY} bytes"),
    )
}

pub(crate) fn error(status: StatusCode, reason: &str) -> Answer {
    json_answer(status, &json!({ "protocol": PROTOCOL, "error": reason }))
}

pub(crate) fn json_answer(status: StatusCode, value: &impl Serialize) -> Answer {
    let body = serde_json::to_vec(value).unwrap_or_default();
    answer(status, "application/json", body)
}

fn html_answer(page: String) -> Answer {
    let mut answer = answer(
        StatusCode::OK,
        "text/html; charset=utf-8",
        page.into_bytes(),
    );
    answer.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'"),
    );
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
        let page = html_answer(String::new());
        assert_eq!(
            page.headers()[header::CONTENT_SECURITY_POLICY],
            "default-src 'none'; style-src 'unsafe-inline'"
        );
        assert_eq!(page.headers()[header::CACHE_CONTROL], "no-store");
    }
}
