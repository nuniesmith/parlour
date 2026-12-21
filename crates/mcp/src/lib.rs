//! MCP tools for testing one private Parlour server (R21-09, R21-10).
//!
//! Two contexts, never mixed in one process:
//! - **profile**: a device token, so the profile is chosen when the token
//!   is made and the server never grants it admin rights. Reads:
//!   `identity`, `home`, `search`, `item`. Write: `playback_trial`.
//! - **admin**: a web session of an admin account. Read: `job_status`.
//!   Write: `scan_library`.
//!
//! The target is fixed at startup and no tool takes a URL or path. Reads
//! write nothing (`mcp_flow` compares the database to prove it). Writes
//! run only on fixtures named in the environment and only after the
//! person confirms in their client ([`session`]). Results drop
//! credentials, media URLs and file paths before they reach the model.

use reqwest::{header, Client, Method, StatusCode, Url};
use serde_json::{json, Map, Value};
use std::time::Duration;
use uuid::Uuid;

pub mod session;
mod writes;

pub use session::Session;

/// Newest first; an unknown version gets the newest.
const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Context {
    Profile,
    Admin,
}

/// The fixtures writes may touch, each with the name the confirmation
/// shows and the server must report before anything is written.
#[derive(Default)]
pub struct Trials {
    /// The device token's profile name (`playback_trial`).
    pub profile: Option<String>,
    /// Items `playback_trial` may play, with their titles.
    pub items: Vec<(Uuid, String)>,
    /// Libraries `scan_library` may scan, with their names.
    pub libraries: Vec<(Uuid, String)>,
}

/// `uuid=Name;uuid=Name`, as set in the environment.
pub fn parse_fixtures(list: &str) -> Result<Vec<(Uuid, String)>, String> {
    list.split(';')
        .filter(|e| !e.trim().is_empty())
        .map(|entry| {
            let (id, name) = entry
                .split_once('=')
                .ok_or_else(|| format!("Write fixtures as ID=Name, not {entry:?}."))?;
            let id = Uuid::parse_str(id.trim()).map_err(|_| format!("{id:?} is not a UUID."))?;
            let name = name.trim();
            if name.is_empty() {
                return Err(format!("Name the fixture {id}."));
            }
            Ok((id, name.to_owned()))
        })
        .collect()
}

/// One connection to one server. Holds a credential, so it has no `Debug`.
pub struct Server {
    context: Context,
    origin: String,
    credential: String,
    http: Client,
    trials: Trials,
}

impl Server {
    /// `target` is the server's origin: HTTPS, or HTTP on loopback for
    /// tests. `credential` is a device token (profile) or the value of
    /// the `parlour_session` cookie (admin).
    pub fn new(context: Context, target: &str, credential: &str) -> Result<Self, String> {
        let url =
            Url::parse(target.trim()).map_err(|_| "Set a valid server origin.".to_string())?;
        let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if !(url.scheme() == "https" || url.scheme() == "http" && loopback)
            || !url.username().is_empty()
            || url.password().is_some()
            || !matches!(url.path(), "" | "/")
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(
                "Set an HTTPS origin without a path, or HTTP on loopback for tests.".into(),
            );
        }
        let credential = credential.trim();
        if credential.is_empty()
            || credential
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || c == ';')
        {
            return Err("Set the credential to a single token value.".into());
        }
        let http = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|_| "Could not start the HTTP client.".to_string())?;
        Ok(Self {
            context,
            origin: url.origin().ascii_serialization(),
            credential: credential.to_owned(),
            http,
            trials: Trials::default(),
        })
    }

    /// Allow writes on these fixtures. Without them no write tool is listed.
    pub fn with_trials(mut self, trials: Trials) -> Self {
        self.trials = trials;
        self
    }

    fn can_trial(&self) -> bool {
        self.context == Context::Profile
            && self.trials.profile.is_some()
            && !self.trials.items.is_empty()
    }

    fn can_scan(&self) -> bool {
        self.context == Context::Admin && !self.trials.libraries.is_empty()
    }

    pub fn tools(&self) -> Value {
        let read = json!({"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false});
        let write = json!({"readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false});
        let none = json!({"type": "object", "properties": {}, "additionalProperties": false});
        let id = |what: &str| {
            json!({"type": "object", "required": ["id"], "additionalProperties": false,
            "properties": {"id": {"type": "string", "format": "uuid", "description": what}}})
        };
        let mut tools = match self.context {
            Context::Profile => vec![
                json!({"name": "identity", "description": "The server's stable ID. Use it to confirm the configured server before other checks.", "inputSchema": none, "annotations": read}),
                json!({"name": "home", "description": "The token's profile Home: visible libraries and video rows.", "inputSchema": none, "annotations": read}),
                json!({"name": "search", "description": "Titles this profile can see whose title matches q. Does not save a recent search.", "annotations": read,
                    "inputSchema": {"type": "object", "required": ["q"], "additionalProperties": false,
                        "properties": {"q": {"type": "string", "minLength": 2, "maxLength": 200}}}}),
                json!({"name": "item", "description": "One title this profile can see, with its children and this profile's watch state.", "inputSchema": id("Item ID from home or search"), "annotations": read}),
            ],
            Context::Admin => vec![
                json!({"name": "job_status", "description": "One background job's kind, status, progress and result.", "inputSchema": id("Job ID"), "annotations": read}),
            ],
        };
        if self.can_trial() {
            let items: Vec<String> = self
                .trials
                .items
                .iter()
                .map(|(id, _)| id.to_string())
                .collect();
            tools.push(json!({"name": "playback_trial",
                "description": "Play one test fixture as this profile: plan, start, check the stream's first bytes, report progress every 10 s, then stop. Writes the profile's watch history. The person confirms first.",
                "annotations": write,
                "inputSchema": {"type": "object", "required": ["id"], "additionalProperties": false, "properties": {
                    "id": {"type": "string", "enum": items},
                    "seconds": {"type": "integer", "minimum": 1, "maximum": 300, "default": 30}}}}));
        }
        if self.can_scan() {
            let libraries: Vec<String> = self
                .trials
                .libraries
                .iter()
                .map(|(id, _)| id.to_string())
                .collect();
            tools.push(json!({"name": "scan_library",
                "description": "Scan one test library and follow the job until it ends or the wait runs out. The person confirms first.",
                "annotations": write,
                "inputSchema": {"type": "object", "required": ["id"], "additionalProperties": false, "properties": {
                    "id": {"type": "string", "enum": libraries},
                    "wait_seconds": {"type": "integer", "minimum": 5, "maximum": 1800, "default": 600}}}}));
        }
        json!({ "tools": tools })
    }

    /// Run a read tool. Invalid arguments fail before any request is sent.
    pub async fn call(&self, name: &str, args: &Value) -> Value {
        let outcome = match self.request(name, args) {
            Ok((path, query, auth)) => self.get(&path, query, auth).await,
            Err(e) => Err(e),
        };
        result(outcome)
    }

    fn request(&self, name: &str, args: &Value) -> Result<(String, Option<String>, bool), String> {
        let uuid = || {
            args["id"]
                .as_str()
                .and_then(|s| Uuid::parse_str(s).ok())
                .ok_or_else(|| "Pass id as a UUID.".to_string())
        };
        match (self.context, name) {
            (Context::Profile, "identity") => Ok(("server/identity".into(), None, false)),
            (Context::Profile, "home") => Ok(("home".into(), None, true)),
            (Context::Profile, "search") => {
                let q = args["q"].as_str().map(str::trim).unwrap_or("");
                if !(2..=200).contains(&q.chars().count()) {
                    return Err("Pass q with 2 to 200 characters.".into());
                }
                Ok(("search".into(), Some(q.to_owned()), true))
            }
            (Context::Profile, "item") => Ok((format!("items/{}", uuid()?), None, true)),
            (Context::Admin, "job_status") => Ok((format!("admin/jobs/{}", uuid()?), None, true)),
            _ => Err(format!("Unknown tool {name:?}.")),
        }
    }

    async fn get(&self, path: &str, q: Option<String>, auth: bool) -> Result<Value, String> {
        let query: Vec<(&str, String)> = q.into_iter().map(|q| ("q", q)).collect();
        let (status, body) = self.send(Method::GET, path, &query, None, auth).await?;
        if status == StatusCode::OK {
            return Ok(body);
        }
        let reason = body["error"]["message"].as_str().unwrap_or("no detail");
        Err(match status {
            StatusCode::UNAUTHORIZED => {
                format!("The server refused the credential ({reason}). Replace it.")
            }
            StatusCode::NOT_FOUND => {
                format!("Not found or not visible to this context ({reason}).")
            }
            _ => format!("The server answered {} ({reason}).", status.as_u16()),
        })
    }

    /// One call under `/api/v1` on the fixed origin.
    async fn send(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
        auth: bool,
    ) -> Result<(StatusCode, Value), String> {
        let mut req = self
            .http
            .request(method, format!("{}/api/v1/{path}", self.origin))
            .query(query);
        if let Some(body) = body {
            req = req.json(body);
        }
        if auth {
            req = match self.context {
                Context::Profile => req.bearer_auth(&self.credential),
                Context::Admin => req.header(
                    header::COOKIE,
                    format!("parlour_session={}", self.credential),
                ),
            };
        }
        let res = req
            .send()
            .await
            .map_err(|_| "Could not reach the server.".to_string())?;
        let status = res.status();
        Ok((status, res.json().await.unwrap_or(Value::Null)))
    }
}

/// A tool result: redacted on success, plain text on failure.
fn result(outcome: Result<Value, String>) -> Value {
    match outcome {
        Ok(value) => {
            let value = redact(value);
            let structured = if value.is_object() {
                value.clone()
            } else {
                json!({ "result": value })
            };
            json!({"content": [{"type": "text", "text": value.to_string()}], "structuredContent": structured})
        }
        Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
    }
}

/// Drop credentials, media URLs and file paths, however deep.
pub fn redact(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .filter(|(k, v)| !secret_key(k) && !media_link(v))
                .map(|(k, v)| (k, redact(v)))
                .collect::<Map<_, _>>(),
        ),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .filter(|v| !media_link(v))
                .map(redact)
                .collect(),
        ),
        other => other,
    }
}

fn secret_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    ["url", "token", "password", "secret", "cookie", "pin"]
        .iter()
        .any(|s| key.split('_').any(|part| part == *s))
        || key == "path"
        || key.ends_with("_path")
}

fn media_link(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|s| s.contains("/api/v1/") || s.contains("token=") || s.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn admin() -> Server {
        Server::new(Context::Admin, "http://127.0.0.1:9", "session").unwrap()
    }

    fn names(s: &Server) -> Vec<String> {
        s.tools()["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn only_https_or_loopback_origins() {
        for ok in [
            "https://parlour.example",
            "http://127.0.0.1:8585/",
            "http://localhost:1",
        ] {
            assert!(Server::new(Context::Profile, ok, "t").is_ok(), "{ok}");
        }
        for bad in [
            "http://parlour.example",
            "https://a@parlour.example",
            "https://parlour.example/api",
            "https://parlour.example/?x=1",
            "ftp://parlour.example",
        ] {
            assert!(Server::new(Context::Profile, bad, "t").is_err(), "{bad}");
        }
        assert!(Server::new(Context::Profile, "https://parlour.example", "a b").is_err());
    }

    #[test]
    fn contexts_expose_separate_tools() {
        let profile = Server::new(Context::Profile, "https://p.example", "t").unwrap();
        assert_eq!(names(&profile), ["identity", "home", "search", "item"]);
        assert_eq!(names(&admin()), ["job_status"]);
        assert!(profile
            .request("job_status", &json!({"id": Uuid::new_v4()}))
            .is_err());
        assert!(admin().request("home", &json!({})).is_err());
    }

    #[test]
    fn writes_need_named_fixtures_in_their_own_context() {
        let item = Uuid::new_v4();
        let fixtures = || Trials {
            profile: Some("MCP tester".into()),
            items: vec![(item, "Harbour".into())],
            libraries: vec![(item, "Test films".into())],
        };
        let profile = Server::new(Context::Profile, "https://p.example", "t")
            .unwrap()
            .with_trials(fixtures());
        assert_eq!(
            names(&profile),
            ["identity", "home", "search", "item", "playback_trial"]
        );
        assert_eq!(
            names(&admin().with_trials(fixtures())),
            ["job_status", "scan_library"]
        );
        let unnamed = Trials {
            profile: None,
            ..fixtures()
        };
        let profile = Server::new(Context::Profile, "https://p.example", "t")
            .unwrap()
            .with_trials(unnamed);
        assert!(!names(&profile).contains(&"playback_trial".to_owned()));
        assert_eq!(
            parse_fixtures(&format!(" {item} = Harbour ; ")).unwrap(),
            [(item, "Harbour".to_owned())]
        );
        assert!(parse_fixtures("not-a-uuid=Harbour").is_err());
        assert!(parse_fixtures(&format!("{item}=")).is_err());
    }

    #[tokio::test]
    async fn bad_arguments_fail_before_any_request() {
        // Port 9 has no listener: reaching the network would read "Could not reach".
        let out = admin().call("job_status", &json!({"id": "../users"})).await;
        assert_eq!(out["isError"], true);
        assert_eq!(out["content"][0]["text"], "Pass id as a UUID.");
    }

    #[test]
    fn redaction_drops_links_credentials_and_paths() {
        let v = redact(json!({
            "title": "Harbour", "has_poster": true, "poster_item_id": "x", "pinned": false,
            "stream_url": "/api/v1/stream/a?token=s", "token": "s", "path": "/media/a.mkv",
            "files": [{"container": "mkv", "file_path": "/media/a.mkv"}],
            "links": ["/api/v1/subtitles/a", "kept"]
        }));
        assert_eq!(
            v,
            json!({"title": "Harbour", "has_poster": true, "poster_item_id": "x", "pinned": false,
            "files": [{"container": "mkv"}], "links": ["kept"]})
        );
    }
}
