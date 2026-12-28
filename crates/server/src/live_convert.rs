//! D151: a live channel converted for the players that can't show it as
//! it is.
//!
//! - **It reads the channel's run**, not the provider: the run's own HLS
//!   window on disk ([`crate::live_runner`]). So a channel takes one tuner
//!   however it is watched, and failover stays the run's.
//! - **One conversion per run**, shared by everyone who needs it: H.264
//!   and AAC, in the run's folder under [`FOLDER`]. What is H.264 or AAC
//!   (or MP3) already is copied.
//! - **It is a viewer's conversion**: it counts against the encoder's
//!   budget beside films ([`crate::transcode`]), and a download's gives way
//!   to it. When there is no room the viewer is told so.
//! - It ends with its run, or after the idle grace when nobody asks for it
//!   while others watch the channel as it is.
//! - When a card fails before the first segment, the CPU tries once. The
//!   failure counts against the card only if that works (D78): a channel
//!   that no encoder can make must not stop films from being converted.
//! - However it ends, its files go, so that a player gets a 404 and asks
//!   for the channel again.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use parlour_transcode::budget::RungCost;
use parlour_transcode::live::Picture;
use parlour_transcode::BackendKind;
use uuid::Uuid;

use crate::error::AppError;
use crate::http::AppState;
use crate::live_runner::{InputFacts, RunState, PLAYLIST, STALL_TIMEOUT, START_TIMEOUT};

/// The conversion's folder inside its run's.
pub const FOLDER: &str = "converted";

#[derive(Clone, Copy, PartialEq)]
enum State {
    Starting,
    Live,
    Failed,
}

struct Conversion {
    run: u64,
    state: State,
    plan: Plan,
    last_access: Instant,
}

/// What one conversion makes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Plan {
    /// `None`: the picture is copied, or there is none.
    pub picture: Option<Picture>,
    pub sound: bool,
}

/// Every channel's conversion, by channel.
#[derive(Default)]
pub(crate) struct Conversions(Mutex<HashMap<Uuid, Conversion>>);

impl Conversions {
    /// Whether a picture is being converted.
    pub fn encoding(&self) -> bool {
        self.costs().next().is_some()
    }

    /// What the conversions going on take, and of which encoder.
    pub fn costs(&self) -> impl Iterator<Item = (BackendKind, RungCost)> {
        let all = self.0.lock().unwrap();
        let costs: Vec<_> = all
            .values()
            .filter(|c| c.state != State::Failed)
            .filter_map(|c| c.plan.picture)
            .map(|p| (p.backend, p.cost()))
            .collect();
        costs.into_iter()
    }

    /// Someone asked for the channel's converted stream.
    pub fn touch(&self, channel: Uuid) {
        if let Some(c) = self.0.lock().unwrap().get_mut(&channel) {
            c.last_access = Instant::now();
        }
    }

    fn of(&self, channel: Uuid, run: u64) -> Option<(State, Plan)> {
        let all = self.0.lock().unwrap();
        all.get(&channel)
            .filter(|c| c.run == run)
            .map(|c| (c.state, c.plan))
    }

    fn set(&self, channel: Uuid, run: u64, change: impl FnOnce(&mut Conversion)) {
        let mut all = self.0.lock().unwrap();
        if let Some(c) = all.get_mut(&channel).filter(|c| c.run == run) {
            change(c);
        }
    }

    fn idle_for(&self, channel: Uuid) -> Duration {
        let all = self.0.lock().unwrap();
        all.get(&channel)
            .map_or(Duration::MAX, |c| c.last_access.elapsed())
    }

    fn end(&self, channel: Uuid, run: u64) {
        let mut all = self.0.lock().unwrap();
        if all.get(&channel).is_some_and(|c| c.run == run) {
            all.remove(&channel);
        }
    }
}

/// How to make `input` something every player shows. `Err`: why not, to
/// follow the sentence that says what the player can't decode.
fn plan(app: &AppState, input: &InputFacts) -> Result<Plan, &'static str> {
    let sound = input
        .audio
        .as_deref()
        .is_some_and(|c| !matches!(c, "aac" | "mp3"));
    if input.video.as_deref().is_none_or(|c| c == "h264") {
        if !sound {
            return Err("There is nothing simpler to convert it to.");
        }
        return Ok(Plan {
            picture: None,
            sound,
        });
    }
    let backend = app
        .transcoding
        .preferred()
        .ok_or("This server can't convert video now.")?;
    let tonemap = match input.hdr {
        None => None,
        Some(transfer) => Some(parlour_transcode::hls::ToneMap {
            transfer,
            mapper: app
                .transcoding
                .cpu_tonemapper()
                .ok_or("This server can't convert HDR video.")?,
        }),
    };
    let size = |v: Option<i32>, or: u32| v.and_then(|v| u32::try_from(v).ok()).unwrap_or(or);
    Ok(Plan {
        picture: Some(Picture {
            backend,
            width: size(input.width, 1920),
            height: size(input.height, 1080),
            fps: input.fps,
            tonemap,
        }),
        sound,
    })
}

/// Join `run`'s conversion, or start one, and wait up to `wait` for its
/// first segment. `why`: what the player can't decode, for a refusal.
pub(crate) async fn ensure(
    app: &AppState,
    channel: Uuid,
    run: u64,
    input: &InputFacts,
    why: &str,
    wait: Duration,
) -> Result<Plan, AppError> {
    let conversions = &app.transcodes.live;
    if !matches!(conversions.of(channel, run), Some((s, _)) if s != State::Failed) {
        let plan = plan(app, input).map_err(|no| AppError::Unplayable(format!("{why} {no}")))?;
        let slot = match &plan.picture {
            Some(p) => crate::transcode::live_room(app, p.backend, p.cost()).ok_or_else(|| {
                AppError::Unavailable(format!(
                    "{why} The server is converting as many videos as it can. Try again when \
                     one of them ends."
                ))
            })?,
            None => None,
        };
        let mut all = conversions.0.lock().unwrap();
        // Another viewer can have started it meanwhile.
        if !all
            .get(&channel)
            .is_some_and(|c| c.run == run && c.state != State::Failed)
        {
            all.insert(
                channel,
                Conversion {
                    run,
                    state: State::Starting,
                    plan,
                    last_access: Instant::now(),
                },
            );
            tokio::spawn(drive(app.clone(), channel, run, plan, slot));
        }
    }
    let until = Instant::now() + wait;
    loop {
        match conversions.of(channel, run) {
            Some((State::Live, plan)) => return Ok(plan),
            Some((State::Starting, _)) if Instant::now() < until => {}
            Some((State::Starting, _)) => {
                return Err(AppError::Unavailable(
                    "The channel is still starting. Try again in a moment.".into(),
                ))
            }
            _ => {
                return Err(AppError::Upstream(format!(
                    "{why} The server couldn't convert it."
                )))
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The conversion itself, on the plan's encoder and then on the CPU.
async fn drive(
    app: AppState,
    channel: Uuid,
    run: u64,
    first: Plan,
    _slot: Option<tokio::sync::OwnedSemaphorePermit>,
) {
    let mut plans = vec![first];
    if let Some(p) = first
        .picture
        .filter(|p| p.backend != BackendKind::Software && app.transcoding.software_works())
    {
        plans.push(Plan {
            picture: Some(Picture {
                backend: BackendKind::Software,
                ..p
            }),
            ..first
        });
    }
    let conversions = &app.transcodes.live;
    let mut failed = None;
    for plan in plans {
        let backend = plan.picture.map(|p| p.backend);
        conversions.set(channel, run, |c| c.plan = plan);
        match attempt(&app, channel, run, &plan, failed).await {
            Ended::Over(why) => {
                tracing::info!(%channel, why, "live conversion ended");
                conversions.end(channel, run);
                return;
            }
            Ended::NeverStarted(why) => {
                tracing::warn!(%channel, backend = backend.map(|b| b.name()), why,
                    "live conversion failed to start");
                failed = backend;
            }
        }
    }
    conversions.set(channel, run, |c| c.state = State::Failed);
}

enum Ended {
    Over(&'static str),
    NeverStarted(String),
}

/// One try, in a folder of its own. `failed`: the encoder that couldn't.
async fn attempt(
    app: &AppState,
    channel: Uuid,
    run: u64,
    plan: &Plan,
    failed: Option<BackendKind>,
) -> Ended {
    // Asked for here too, so the run doesn't go idle while this starts.
    let Ok(dir) = app.playback.live.touch(channel, None) else {
        return Ended::Over("the channel stopped");
    };
    let dir: PathBuf = dir.join(FOLDER);
    let _ = tokio::fs::remove_dir_all(&dir).await;
    if tokio::fs::create_dir_all(&dir).await.is_err() {
        return Ended::NeverStarted("its folder could not be made".into());
    }
    let ended = convert(app, channel, run, plan, failed, &dir).await;
    let _ = tokio::fs::remove_dir_all(&dir).await;
    ended
}

async fn convert(
    app: &AppState,
    channel: Uuid,
    run: u64,
    plan: &Plan,
    failed: Option<BackendKind>,
    dir: &Path,
) -> Ended {
    use parlour_transcode::ffmpeg as ff;
    let live = &app.playback.live;
    let conversions = &app.transcodes.live;
    let args: Vec<String> = ff::PROGRESS_ARGS
        .iter()
        .map(|a| a.to_string())
        .chain(parlour_transcode::live::args(
            &format!("../{PLAYLIST}"),
            plan.picture.as_ref(),
            plan.sound,
            &crate::live_runner::hls_args(),
        ))
        .collect();
    tracing::info!(%channel, command = %args.join(" "), "live conversion starting ffmpeg");
    let bin = crate::transcode::ffmpeg_command();
    // Dropped, its FFmpeg is killed.
    let ffmpeg = ff::run_watched(&bin, &args, dir, STALL_TIMEOUT, |_| {});
    tokio::pin!(ffmpeg);
    let started = Instant::now();
    let playlist = dir.join(PLAYLIST);
    let mut playing = false;
    let mut tick = tokio::time::interval(Duration::from_millis(200));
    loop {
        tokio::select! {
            ended = &mut ffmpeg => {
                if playing {
                    return Ended::Over("ffmpeg stopped");
                }
                return Ended::NeverStarted(match ended {
                    Ok(run) => run.stderr_tail,
                    Err(e) => e.to_string(),
                });
            }
            _ = tick.tick() => {}
        }
        if !matches!(live.state(channel), Some((id, RunState::Live(_))) if id == run) {
            return Ended::Over("the channel stopped");
        }
        if !playing {
            let _ = live.touch(channel, None);
            conversions.touch(channel);
            if tokio::fs::try_exists(&playlist).await.unwrap_or(false) {
                playing = true;
                if let Some(p) = plan.picture {
                    app.transcoding.made(p.backend);
                }
                if let Some(b) = failed {
                    app.transcoding.strike(b);
                }
                conversions.set(channel, run, |c| c.state = State::Live);
            } else if started.elapsed() > START_TIMEOUT {
                return Ended::NeverStarted("no first segment in time".into());
            }
        } else if conversions.idle_for(channel) > live.idle() {
            return Ended::Over("nobody watching it for the idle grace");
        }
    }
}
