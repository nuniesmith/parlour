//! A phone as the remote of a TV (D190).
//!
//! The TV's app keeps one request open for as long as it is in view. With it
//! the TV says what it plays; the answer is the next thing to do, or nothing
//! after 15 seconds, and then it asks again. Whoever uses the same profile
//! elsewhere sees the TVs that ask, and gives them orders.
//!
//! An order lives only as long as somebody waits for it, so a TV that comes
//! back an hour later never starts a film. The TV asks for the title itself,
//! as itself, so what it may play is decided where it always is. Nothing is
//! stored: after a restart the TVs are back with their next request.
//!
//! - `GET /api/v1/televisions` — this profile's TVs that are on, and what
//!   they play.
//! - `POST /api/v1/televisions/{id}/orders` — has one do something, and
//!   answers what it plays then. 404 when it isn't on, or hasn't done it
//!   within 5 seconds.
//! - `POST /api/v1/televisions/listen` — the TV's own request (a device
//!   token only).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::sync::{oneshot, watch};
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::error::AppError;
use crate::http::AppState;
use crate::playback::clean_label;

/// What a TV plays, in its own words.
#[derive(Clone, Serialize, Deserialize)]
struct Playing {
    title: String,
    /// The show and episode, the programme or the artist.
    line: Option<String>,
    /// Its picture, as a path under `/api/v1/`.
    artwork: Option<String>,
    position_ms: i64,
    /// `None` for what has no end, such as a channel.
    duration_ms: Option<i64>,
    paused: bool,
    /// Opening, or waiting for the stream.
    loading: bool,
    /// Why it doesn't play, as the TV's screen says it.
    problem: Option<String>,
    /// Whether something follows, for `next`.
    next: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Action {
    /// A film, episode or extra, from where the profile left it.
    Watch {
        item_id: Uuid,
        /// A file of the edition to play (D158).
        file_id: Option<Uuid>,
        /// The playlist it plays from (D189).
        playlist_id: Option<Uuid>,
    },
    Tune {
        channel_id: Uuid,
    },
    Pause,
    Resume,
    Seek {
        position_ms: i64,
    },
    Next,
    Stop,
}

struct Order {
    id: Uuid,
    action: Action,
    /// Gone when nobody waits for it any more.
    done: oneshot::Sender<TelevisionDto>,
}

struct Television {
    profile_id: Uuid,
    name: String,
    playing: Option<Playing>,
    /// When it said so.
    said: Instant,
    /// The requests it has open, and when the last one ended.
    open: usize,
    asked: Instant,
    orders: Vec<Order>,
}

#[derive(Serialize)]
struct TelevisionDto {
    id: Uuid,
    name: String,
    playing: Option<Playing>,
}

impl Television {
    /// What it plays by now: it only says so when something changes.
    fn seen(&self, id: Uuid) -> TelevisionDto {
        let mut playing = self.playing.clone();
        if let Some(p) = playing.as_mut().filter(|p| !p.paused && !p.loading) {
            p.position_ms += self.said.elapsed().as_millis() as i64;
            if let Some(end) = p.duration_ms {
                p.position_ms = p.position_ms.min(end);
            }
        }
        TelevisionDto {
            id,
            name: self.name.clone(),
            playing,
        }
    }
}

/// The TVs that are on, by the device token each signed in with.
pub struct Televisions {
    on: Mutex<HashMap<Uuid, Television>>,
    /// Marked with every new order.
    ordered: watch::Sender<()>,
    /// How long a TV's request waits for an order. Both apps give up on a
    /// request after 20 seconds.
    wait: Duration,
    /// How long an order waits for the TV.
    patience: Duration,
    /// How long a TV that stopped asking is still taken to be on: its network
    /// may drop out for a moment.
    grace: Duration,
}

impl Default for Televisions {
    fn default() -> Self {
        Self::waiting(
            Duration::from_secs(15),
            Duration::from_secs(5),
            Duration::from_secs(10),
        )
    }
}

impl Televisions {
    /// With other waits, for tests.
    pub fn waiting(wait: Duration, patience: Duration, grace: Duration) -> Self {
        Self {
            on: Mutex::default(),
            ordered: watch::Sender::new(()),
            wait,
            patience,
            grace,
        }
    }

    /// Notes what a TV says, and lets go of the order it has done.
    fn hear(&self, id: Uuid, profile_id: Uuid, said: Said) -> Open<'_> {
        let now = Instant::now();
        let mut on = self.on.lock().unwrap();
        on.retain(|_, tv| tv.open > 0 || tv.asked.elapsed() < self.grace);
        let tv = on.entry(id).or_insert_with(|| Television {
            profile_id,
            name: String::new(),
            playing: None,
            said: now,
            open: 0,
            asked: now,
            orders: Vec::new(),
        });
        // Orders from before it moved to another profile aren't for this one.
        if tv.profile_id != profile_id {
            tv.orders.clear();
        }
        tv.profile_id = profile_id;
        tv.name = clean_label(Some(&said.name), 80).unwrap_or_else(|| "TV".into());
        tv.playing = said.playing.map(|p| Playing {
            title: clean_label(Some(&p.title), 300).unwrap_or_default(),
            line: clean_label(p.line.as_deref(), 300),
            artwork: clean_label(p.artwork.as_deref(), 300),
            problem: clean_label(p.problem.as_deref(), 300),
            ..p
        });
        tv.said = now;
        tv.open += 1;
        if let Some(at) = tv.orders.iter().position(|o| Some(o.id) == said.done) {
            let order = tv.orders.remove(at);
            let _ = order.done.send(tv.seen(id));
        }
        Open { all: self, id }
    }

    /// The first order somebody still waits for.
    fn next(&self, id: Uuid) -> Option<OrderDto> {
        let mut on = self.on.lock().unwrap();
        let orders = &mut on.get_mut(&id)?.orders;
        orders.retain(|o| !o.done.is_closed());
        orders.first().map(|o| OrderDto {
            id: o.id,
            action: o.action.clone(),
        })
    }

    fn seen(&self, profile_id: Uuid) -> Vec<TelevisionDto> {
        let on = self.on.lock().unwrap();
        let mut seen: Vec<_> = on
            .iter()
            .filter(|(_, tv)| self.is_on(tv, profile_id))
            .map(|(id, tv)| tv.seen(*id))
            .collect();
        seen.sort_by(|a, b| (&a.name, a.id).cmp(&(&b.name, b.id)));
        seen
    }

    fn is_on(&self, tv: &Television, profile_id: Uuid) -> bool {
        tv.profile_id == profile_id && (tv.open > 0 || tv.asked.elapsed() < self.grace)
    }

    fn order(
        &self,
        id: Uuid,
        profile_id: Uuid,
        action: Action,
    ) -> Option<oneshot::Receiver<TelevisionDto>> {
        let (done, answer) = oneshot::channel();
        let mut on = self.on.lock().unwrap();
        let tv = on.get_mut(&id).filter(|tv| self.is_on(tv, profile_id))?;
        tv.orders.push(Order {
            id: Uuid::new_v4(),
            action,
            done,
        });
        self.ordered.send_replace(());
        Some(answer)
    }
}

/// A TV's open request.
struct Open<'a> {
    all: &'a Televisions,
    id: Uuid,
}

impl Drop for Open<'_> {
    fn drop(&mut self) {
        if let Some(tv) = self.all.on.lock().unwrap().get_mut(&self.id) {
            tv.open -= 1;
            tv.asked = Instant::now();
        }
    }
}

fn active_profile(user: &AuthUser) -> Result<Uuid, AppError> {
    user.active_profile_id
        .ok_or_else(|| AppError::BadRequest("select a profile first".into()))
}

#[derive(Deserialize)]
struct Said {
    name: String,
    playing: Option<Playing>,
    /// The last order it did.
    done: Option<Uuid>,
}

#[derive(Serialize)]
struct OrderDto {
    id: Uuid,
    #[serde(flatten)]
    action: Action,
}

#[derive(Serialize)]
struct Told {
    order: Option<OrderDto>,
}

async fn listen(
    State(app): State<AppState>,
    user: AuthUser,
    Json(said): Json<Said>,
) -> Result<Json<Told>, AppError> {
    let id = user
        .device_id()
        .ok_or_else(|| AppError::BadRequest("only an app can be a TV".into()))?;
    let all = &app.televisions;
    let mut ordered = all.ordered.subscribe();
    let _open = all.hear(id, active_profile(&user)?, said);
    let order = tokio::time::timeout(all.wait, async {
        loop {
            if let Some(order) = all.next(id) {
                return Some(order);
            }
            ordered.changed().await.ok()?;
        }
    })
    .await
    .ok()
    .flatten();
    Ok(Json(Told { order }))
}

async fn list(
    State(app): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<TelevisionDto>>, AppError> {
    Ok(Json(app.televisions.seen(active_profile(&user)?)))
}

async fn order(
    State(app): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(action): Json<Action>,
) -> Result<Json<TelevisionDto>, AppError> {
    let silent = || AppError::NotFound("that TV isn't answering".into());
    let id = Uuid::parse_str(&id).map_err(|_| silent())?;
    let answer = app
        .televisions
        .order(id, active_profile(&user)?, action)
        .ok_or_else(silent)?;
    match tokio::time::timeout(app.televisions.patience, answer).await {
        Ok(Ok(tv)) => Ok(Json(tv)),
        _ => Err(silent()),
    }
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/televisions", get(list))
        .route("/api/v1/televisions/listen", post(listen))
        .route("/api/v1/televisions/{id}/orders", post(order))
}
