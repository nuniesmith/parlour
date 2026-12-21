//! The two bounded writes (R21-10). Each runs only on a fixture named in
//! the environment, only after the person confirms ([`crate::session`]),
//! and checks the server's own name for the fixture before it writes.

use crate::session::cancelled;
use crate::{Context, Server};
use reqwest::{Method, StatusCode};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;

/// How often a trial reports progress, as the apps do.
const PROGRESS_EVERY: Duration = Duration::from_secs(10);
/// How often a scan's job is read.
const POLL_EVERY: Duration = Duration::from_secs(1);

pub(crate) enum Plan {
    Trial {
        item: Uuid,
        title: String,
        seconds: u64,
    },
    Scan {
        library: Uuid,
        name: String,
        wait: u64,
    },
}

impl Server {
    pub(crate) fn instructions(&self) -> String {
        let mut text = match self.context {
            Context::Profile => "Checks as one preselected Parlour test profile.",
            Context::Admin => "Parlour job status for an administrator.",
        }
        .to_owned();
        if self.can_trial() || self.can_scan() {
            text.push_str(" Write tools ask the person to confirm before they send anything.");
        }
        text
    }

    /// The write a call asks for, or `None` for a read. Arguments are
    /// checked here, before anyone is asked.
    pub(crate) fn plan(&self, name: &str, args: &Value) -> Option<Result<Plan, String>> {
        let fixture = |list: &[(Uuid, String)]| {
            let id = args["id"].as_str().and_then(|s| Uuid::parse_str(s).ok());
            list.iter()
                .find(|(f, _)| Some(*f) == id)
                .cloned()
                .ok_or_else(|| "Pass id as one of the listed test fixtures.".to_string())
        };
        let number =
            |key: &str, default: u64, range: std::ops::RangeInclusive<u64>| match &args[key] {
                Value::Null => Ok(default),
                v => v.as_u64().filter(|n| range.contains(n)).ok_or_else(|| {
                    format!("Pass {key} from {} to {}.", range.start(), range.end())
                }),
            };
        Some(match name {
            "playback_trial" if self.can_trial() => (|| {
                let (item, title) = fixture(&self.trials.items)?;
                let seconds = number("seconds", 30, 1..=300)?;
                Ok(Plan::Trial {
                    item,
                    title,
                    seconds,
                })
            })(),
            "scan_library" if self.can_scan() => (|| {
                let (library, name) = fixture(&self.trials.libraries)?;
                let wait = number("wait_seconds", 600, 5..=1800)?;
                Ok(Plan::Scan {
                    library,
                    name,
                    wait,
                })
            })(),
            _ => return None,
        })
    }

    /// What the person is asked: target, fixture, duration and effects.
    pub(crate) fn confirmation(&self, plan: &Plan) -> String {
        let server = &self.origin;
        match plan {
            Plan::Trial { title, seconds, .. } => {
                let profile = self.trials.profile.as_deref().unwrap_or_default();
                format!(
                    "Play \"{title}\" on {server} as the profile \"{profile}\" for {seconds} seconds? \
                     This starts a play session other admins can see, reads the stream's first bytes, \
                     and saves the position to that profile's watch history; it may mark the title played."
                )
            }
            Plan::Scan { name, wait, .. } => format!(
                "Scan the library \"{name}\" on {server} and follow the job for up to {wait} seconds? \
                 This queues a scan job that adds, updates and removes that library's catalogue \
                 entries to match its folders. A scan cannot be stopped once it starts."
            ),
        }
    }

    pub(crate) async fn execute(
        &self,
        plan: Plan,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<Value, String> {
        match plan {
            Plan::Trial {
                item,
                title,
                seconds,
            } => self.trial(item, &title, seconds, cancel).await,
            Plan::Scan {
                library,
                name,
                wait,
            } => self.scan(library, &name, wait, cancel).await,
        }
    }

    /// A call that must answer `expect`; else its reason.
    async fn must(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
        expect: StatusCode,
    ) -> Result<Value, String> {
        let (status, value) = self.send(method, path, &[], body, true).await?;
        if status == expect {
            return Ok(value);
        }
        let reason = value["error"]["message"].as_str().unwrap_or("no detail");
        Err(format!("{path} answered {} ({reason}).", status.as_u16()))
    }

    async fn check_name(&self, path: &str, field: &str, want: &str) -> Result<(), String> {
        let value = self.must(Method::GET, path, None, StatusCode::OK).await?;
        let found = value.pointer(field).and_then(Value::as_str).unwrap_or("");
        if found == want {
            Ok(())
        } else {
            Err(format!(
                "The server calls this fixture \"{found}\", not \"{want}\". Nothing was written."
            ))
        }
    }

    async fn trial(
        &self,
        item: Uuid,
        title: &str,
        seconds: u64,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<Value, String> {
        let profile = self.trials.profile.as_deref().unwrap_or_default();
        self.check_name("auth/me", "/active_profile/name", profile)
            .await?;
        self.check_name(&format!("items/{item}"), "/title", title)
            .await?;
        let plan = self
            .must(
                Method::POST,
                &format!("items/{item}/playback-info"),
                Some(&json!({})),
                StatusCode::OK,
            )
            .await?;
        // From here the server may hold a transcode or a session, so the
        // trial always ends with `stopped`, whatever happens.
        let duration = plan["duration_ms"].as_i64();
        let mut report = json!({
            "item_id": item, "file_id": plan["file_id"], "transcode_id": plan["transcode_id"],
            "position_ms": plan["resume_position_ms"].as_i64().unwrap_or(0),
            "duration_ms": duration,
        });
        let start = report["position_ms"].as_i64().unwrap_or(0);
        let mut outcome = "completed";
        let played = self
            .play(
                &plan,
                &mut report,
                start,
                duration,
                seconds,
                cancel,
                &mut outcome,
            )
            .await;
        let stopped = self
            .must(
                Method::POST,
                "playback/stopped",
                Some(&report),
                StatusCode::NO_CONTENT,
            )
            .await;
        let (bytes, session) = played?;
        stopped?;
        Ok(json!({
            "item": title, "profile": profile, "session_id": session,
            "action": plan["action"], "stream_bytes": bytes,
            "position_ms": report["position_ms"], "outcome": outcome,
        }))
    }

    /// Between playback-info and `stopped`: read the stream, start, and
    /// report progress until the time is up, the call is cancelled or an
    /// admin stops the session. Returns the bytes read and the session.
    #[allow(clippy::too_many_arguments)]
    async fn play(
        &self,
        plan: &Value,
        report: &mut Value,
        start: i64,
        duration: Option<i64>,
        seconds: u64,
        cancel: &mut watch::Receiver<bool>,
        outcome: &mut &'static str,
    ) -> Result<(usize, Value), String> {
        let bytes = self
            .first_bytes(plan["stream_url"].as_str().unwrap_or(""))
            .await?;
        let started = self
            .must(Method::POST, "playback/start", Some(report), StatusCode::OK)
            .await?;
        report["session_id"] = started["session_id"].clone();
        let began = Instant::now();
        let end = began + Duration::from_secs(seconds);
        loop {
            let next = (Instant::now() + PROGRESS_EVERY).min(end);
            let was_cancelled = tokio::select! {
                _ = tokio::time::sleep_until(next) => false,
                _ = cancelled(cancel) => true,
            };
            let position = start + began.elapsed().as_millis() as i64;
            report["position_ms"] = json!(duration.map_or(position, |d| position.min(d)));
            if was_cancelled {
                *outcome = "cancelled";
                break;
            }
            let (status, _) = self
                .send(Method::POST, "playback/progress", &[], Some(report), true)
                .await?;
            if status == StatusCode::CONFLICT {
                *outcome = "stopped by an administrator";
                break;
            }
            if status != StatusCode::NO_CONTENT {
                return Err(format!("playback/progress answered {}.", status.as_u16()));
            }
            if next >= end {
                break;
            }
        }
        Ok((bytes, started["session_id"].clone()))
    }

    /// The first chunk of the signed stream link. Only a link on this
    /// origin is followed, and the credential is never added to it.
    async fn first_bytes(&self, link: &str) -> Result<usize, String> {
        if !link.starts_with("/api/v1/") {
            return Err("The plan has no stream on this server.".into());
        }
        let mut res = self
            .http
            .get(format!("{}{link}", self.origin))
            .send()
            .await
            .map_err(|_| "Could not reach the stream.".to_string())?;
        if !res.status().is_success() {
            return Err(format!("The stream answered {}.", res.status().as_u16()));
        }
        let chunk = res
            .chunk()
            .await
            .map_err(|_| "The stream broke off.".to_string())?;
        Ok(chunk.map_or(0, |c| c.len()))
    }

    async fn scan(
        &self,
        library: Uuid,
        name: &str,
        wait: u64,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<Value, String> {
        self.check_name(&format!("admin/libraries/{library}"), "/name", name)
            .await?;
        let mut job = self
            .must(
                Method::POST,
                &format!("admin/libraries/{library}/scan"),
                None,
                StatusCode::ACCEPTED,
            )
            .await?;
        let path = format!("admin/jobs/{}", job["id"].as_str().unwrap_or_default());
        let deadline = Instant::now() + Duration::from_secs(wait);
        while !matches!(job["status"].as_str(), Some("succeeded" | "failed")) {
            let next = Instant::now() + POLL_EVERY;
            if next > deadline {
                break;
            }
            tokio::select! {
                _ = tokio::time::sleep_until(next) => {}
                _ = cancelled(cancel) => break,
            }
            job = self.must(Method::GET, &path, None, StatusCode::OK).await?;
        }
        let finished = matches!(job["status"].as_str(), Some("succeeded" | "failed"));
        Ok(json!({
            "library": name, "job_id": job["id"], "status": job["status"], "finished": finished,
            "progress_done": job["progress_done"], "progress_total": job["progress_total"],
            "result": job["result"], "errors": job["errors"],
            "note": if finished { "" } else { "The job is still running; follow it with job_status." },
        }))
    }
}
