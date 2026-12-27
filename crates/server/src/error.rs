//! HTTP error mapping (task F6).
//!
//! API errors are always JSON: `{ "error": { "code", "message" } }`.
//! Internal details are logged, never sent to the client.
//!
//! That includes the framework's own rejections (review/fix loop, CL6
//! reading 2): axum's extractors answer a body that isn't JSON (400),
//! has no JSON content type (415), has a missing or mistyped field
//! (422), or an unreadable path or query in `text/plain`. The
//! [`json_rejections`] layer turns every such plain-text 4xx under
//! `/api/` into this JSON shape, keeping the status; no Parlour handler
//! answers a 4xx in plain text, so only the framework's are touched.

use axum::extract::Request;
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("not found: {0}")]
    NotFound(String),
    #[error("bad request: {0}")]
    BadRequest(String),
    #[error("unauthorized: {0}")]
    Unauthorized(String),
    #[error("conflict: {0}")]
    Conflict(String),
    /// D173: the request is for a profile's page, and the session or device
    /// is on another profile now. 412.
    #[error("another profile is in use")]
    OtherProfile,
    #[error("rate limited, retry in {0}s")]
    RateLimited(u64),
    /// An outside service Parlour asked on the caller's behalf failed
    /// (POD7: Apple's directory). The message is shown to the caller,
    /// so it must not repeat a query or an address.
    #[error("upstream error: {0}")]
    Upstream(String),
    /// LTV6: every tuner or connection a live channel could use is
    /// taken (a source at its limit, a 503, HDHomeRun error 805). A
    /// 503 with its own code, so a player can say so plainly.
    #[error("all tuners in use: {0}")]
    TunersBusy(String),
    /// LTV6: not ready yet (a live channel still starting): 503.
    #[error("unavailable: {0}")]
    Unavailable(String),
    /// LTV6: the client can't decode what it asked for; the message says
    /// why. 422.
    #[error("unplayable: {0}")]
    Unplayable(String),
    /// CL6 reading 5: an AAC copy the server can't make (ffmpeg can't
    /// read the source). Still a 500 — the trouble is the server's file,
    /// not the request — but with its own code and a message a player
    /// can show, matching a manifest's `conversion_failed`. T20: a video
    /// remux that failed answers the same.
    #[error("conversion failed: {0}")]
    ConversionFailed(String),
    /// T21: a copy the server won't start, because it wouldn't fit on
    /// the cache's disk even after the cache deletes all it may. 507,
    /// code `cache_full`, with a message a player can show. Starting the
    /// video again (playback-info) tries again.
    #[error("no room: {0}")]
    NoRoom(String),
    #[error("database error")]
    Db(#[from] parlour_db::DbError),
    #[error("internal error: {0}")]
    Internal(String),
}

impl AppError {
    fn parts(&self) -> (StatusCode, &'static str, String) {
        match self {
            AppError::NotFound(what) => (StatusCode::NOT_FOUND, "not_found", what.clone()),
            AppError::BadRequest(why) => (StatusCode::BAD_REQUEST, "bad_request", why.clone()),
            AppError::Unauthorized(why) => (StatusCode::UNAUTHORIZED, "unauthorized", why.clone()),
            AppError::Conflict(why) => (StatusCode::CONFLICT, "conflict", why.clone()),
            AppError::OtherProfile => (
                StatusCode::PRECONDITION_FAILED,
                "other_profile",
                "another profile is in use here now".to_string(),
            ),
            AppError::RateLimited(secs) => (
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                format!("too many failed attempts — retry in {secs} seconds"),
            ),
            AppError::Upstream(why) => (StatusCode::BAD_GATEWAY, "upstream_error", why.clone()),
            AppError::TunersBusy(why) => (
                StatusCode::SERVICE_UNAVAILABLE,
                "all_tuners_in_use",
                why.clone(),
            ),
            AppError::Unavailable(why) => {
                (StatusCode::SERVICE_UNAVAILABLE, "unavailable", why.clone())
            }
            AppError::Unplayable(why) => {
                (StatusCode::UNPROCESSABLE_ENTITY, "unplayable", why.clone())
            }
            AppError::ConversionFailed(why) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "conversion_failed",
                why.clone(),
            ),
            AppError::NoRoom(why) => (StatusCode::INSUFFICIENT_STORAGE, "cache_full", why.clone()),
            AppError::Db(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "database_error",
                "the database could not complete that request".to_string(),
            ),
            AppError::Internal(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "something went wrong on the server".to_string(),
            ),
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, message) = self.parts();
        if status.is_server_error() {
            tracing::error!(error = %self, code, "request failed");
        }
        (
            status,
            Json(json!({ "error": { "code": code, "message": message } })),
        )
            .into_response()
    }
}

pub type AppResult<T> = Result<T, AppError>;

/// The error code for a framework rejection's status.
fn rejection_code(status: StatusCode) -> &'static str {
    match status {
        StatusCode::NOT_FOUND => "not_found",
        StatusCode::METHOD_NOT_ALLOWED => "method_not_allowed",
        StatusCode::PAYLOAD_TOO_LARGE => "payload_too_large",
        StatusCode::UNSUPPORTED_MEDIA_TYPE => "unsupported_media_type",
        StatusCode::UNPROCESSABLE_ENTITY => "unprocessable",
        _ => "bad_request",
    }
}

/// The longest rejection text carried over into the JSON message.
const REJECTION_TEXT_LIMIT: usize = 16 * 1024;

/// Middleware (CL6 reading 2, LTV9 discrepancy 3): an `/api/` answer
/// that is a client error in `text/plain` — only ever one of axum's own
/// extractor rejections — is re-sent as `{"error": {"code", "message"}}`
/// with the same status and the framework's sentence as the message.
pub async fn json_rejections(req: Request, next: Next) -> Response {
    let api = req.uri().path().starts_with("/api/");
    let res = next.run(req).await;
    if !api || !res.status().is_client_error() {
        return res;
    }
    let plain = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.starts_with("text/plain"));
    if !plain {
        return res;
    }
    let (mut parts, body) = res.into_parts();
    let text = axum::body::to_bytes(body, REJECTION_TEXT_LIMIT)
        .await
        .map(|b| String::from_utf8_lossy(&b).trim().to_string())
        .unwrap_or_default();
    let message = if text.is_empty() {
        parts
            .status
            .canonical_reason()
            .unwrap_or("bad request")
            .to_string()
    } else {
        text
    };
    let body = serde_json::to_vec(&json!({
        "error": { "code": rejection_code(parts.status), "message": message }
    }))
    .unwrap_or_default();
    parts.headers.remove(header::CONTENT_LENGTH);
    parts.headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    Response::from_parts(parts, axum::body::Body::from(body))
}
