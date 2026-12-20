//! Host-local connections. Never return upstream bodies, URLs with credentials or transport errors.
use crate::{auth::AdminUser, error::AppError, http::AppState};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{Client, Url};
use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

fn key_error() -> AppError {
    AppError::Unavailable("Check PARLOUR_INTEGRATION_KEY (32 bytes, base64).".into())
}
fn key() -> Result<LessSafeKey, AppError> {
    let bytes = STANDARD
        .decode(std::env::var("PARLOUR_INTEGRATION_KEY").map_err(|_| key_error())?)
        .map_err(|_| key_error())?;
    Ok(LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, &bytes).map_err(|_| key_error())?,
    ))
}
fn seal(key: &LessSafeKey, context: &str, secret: &str) -> Result<Vec<u8>, AppError> {
    let mut nonce = [0; 12];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| key_error())?;
    let mut body = secret.as_bytes().to_vec();
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(context),
        &mut body,
    )
    .map_err(|_| key_error())?;
    Ok([nonce.as_slice(), &body].concat())
}
fn unseal(key: &LessSafeKey, context: &str, mut data: Vec<u8>) -> Result<String, AppError> {
    let (nonce, body) = data.split_at_mut_checked(12).ok_or_else(key_error)?;
    let bytes = key
        .open_in_place(
            Nonce::try_assume_unique_for_key(nonce).map_err(|_| key_error())?,
            Aad::from(context),
            body,
        )
        .map_err(|_| key_error())?;
    String::from_utf8(bytes.to_vec()).map_err(|_| key_error())
}
pub(crate) fn upstream() -> AppError {
    AppError::Upstream("Connection failed or unexpected service response.".into())
}

#[derive(Deserialize)]
struct Input {
    endpoint: String,
    secret: String,
    username: Option<String>,
    root_path: Option<String>,
    quality_id: Option<i64>,
}
#[derive(Serialize, sqlx::FromRow)]
struct Setting {
    service: String,
    endpoint: String,
    root_path: Option<String>,
    quality_id: Option<i64>,
}

pub(crate) struct Connection {
    client: Client,
    base: String,
    secret: String,
}
impl Connection {
    pub(crate) async fn mapped(
        db: &mut sqlx::PgConnection,
        service: &str,
    ) -> Result<(Self, String, i64), AppError> {
        let (base, data, root, quality): (String, Vec<u8>, String, i64) = sqlx::query_as(
            "SELECT endpoint,credential,root_path,quality_id FROM integrations WHERE service=$1",
        )
        .bind(service)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| AppError::Unavailable("Configure the request service first.".into()))?;
        let secret = unseal(&key()?, &format!("{service}:{base}"), data)?;
        Ok((Self::new(&base, secret)?, root, quality))
    }
    pub(crate) fn new(endpoint: &str, secret: String) -> Result<Self, AppError> {
        let url = Url::parse(endpoint)
            .map_err(|_| AppError::BadRequest("Enter an HTTP or HTTPS address.".into()))?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || secret.trim().is_empty()
        {
            return Err(AppError::BadRequest(
                "Supply the address and credentials separately.".into(),
            ));
        }
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(12))
            .build()
            .map_err(|_| upstream())?;
        Ok(Self {
            client,
            base: url.as_str().trim_end_matches('/').into(),
            secret,
        })
    }
    pub(crate) fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.client
            .request(method, format!("{}{path}", self.base))
            .header("X-Api-Key", &self.secret)
    }
    pub(crate) async fn qb_login(&self, username: Option<&str>) -> Result<String, AppError> {
        let user = username
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| AppError::BadRequest("Enter a username.".into()))?;
        let response = self
            .client
            .post(format!("{}/api/v2/auth/login", self.base))
            .header("Referer", format!("{}/", self.base))
            .form(&[("username", user), ("password", self.secret.as_str())])
            .send()
            .await
            .map_err(|_| upstream())?;
        let cookie = response
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .filter_map(|v| v.split(';').next())
            .find(|v| v.starts_with("SID="))
            .ok_or_else(upstream)?;
        Ok(cookie.to_owned())
    }
    pub(crate) fn qb(
        &self,
        method: reqwest::Method,
        path: &str,
        cookie: &str,
    ) -> reqwest::RequestBuilder {
        self.client
            .request(method, format!("{}/api/v2/{path}", self.base))
            .header("Referer", format!("{}/", self.base))
            .header("Cookie", cookie)
    }
    async fn inspect(&self, service: &str, username: Option<&str>) -> Result<Value, AppError> {
        if service == "qbittorrent" {
            let cookie = self.qb_login(username).await?;
            let version = self
                .qb(reqwest::Method::GET, "app/version", &cookie)
                .send()
                .await
                .map_err(|_| upstream())?
                .error_for_status()
                .map_err(|_| upstream())?
                .text()
                .await
                .map_err(|_| upstream())?;
            if !version.starts_with('v') || !version.contains('.') {
                return Err(upstream());
            }
            return Ok(json!({"version":version}));
        }
        let api = match service {
            "prowlarr" => "/api/v1",
            "radarr" | "sonarr" => "/api/v3",
            _ => return Err(AppError::NotFound("Unknown service".into())),
        };
        let status = self.read(&format!("{api}/system/status")).await?;
        if !status["appName"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(service))
            || !status["version"].is_string()
        {
            return Err(upstream());
        }
        if service == "prowlarr" {
            return Ok(json!({"version":status["version"]}));
        }
        let roots = self.read("/api/v3/rootfolder").await?;
        let profiles = self.read("/api/v3/qualityprofile").await?;
        let roots: Vec<_> = roots
            .as_array()
            .ok_or_else(upstream)?
            .iter()
            .map(|r| r["path"].as_str().ok_or_else(upstream))
            .collect::<Result<_, _>>()?;
        let profiles:Vec<_>=profiles.as_array().ok_or_else(upstream)?.iter().map(|p|Ok(json!({"id":p["id"].as_i64().ok_or_else(upstream)?,"name":p["name"].as_str().ok_or_else(upstream)?}))).collect::<Result<_,AppError>>()?;
        Ok(json!({"version":status["version"],"roots":roots,"profiles":profiles}))
    }
    pub(crate) async fn read(&self, path: &str) -> Result<Value, AppError> {
        let response = self
            .request(reqwest::Method::GET, path)
            .send()
            .await
            .map_err(|_| upstream())?;
        if !response.status().is_success() {
            return Err(upstream());
        }
        response.json().await.map_err(|_| upstream())
    }
}

async fn list(State(s): State<AppState>, _: AdminUser) -> Result<Json<Vec<Setting>>, AppError> {
    Ok(Json(
        sqlx::query_as(
            "SELECT service,endpoint,root_path,quality_id FROM integrations ORDER BY service",
        )
        .fetch_all(&s.pool)
        .await?,
    ))
}
async fn test(
    _: AdminUser,
    Path(service): Path<String>,
    Json(input): Json<Input>,
) -> Result<Json<Value>, AppError> {
    let c = Connection::new(&input.endpoint, input.secret)?;
    Ok(Json(c.inspect(&service, input.username.as_deref()).await?))
}
async fn save(
    State(s): State<AppState>,
    _: AdminUser,
    Path(service): Path<String>,
    Json(input): Json<Input>,
) -> Result<StatusCode, AppError> {
    let key = key()?;
    let c = Connection::new(&input.endpoint, input.secret)?;
    let choices = c.inspect(&service, input.username.as_deref()).await?;
    if matches!(service.as_str(), "sonarr" | "radarr")
        && (!choices["roots"]
            .as_array()
            .is_some_and(|roots| roots.contains(&json!(input.root_path)))
            || !choices["profiles"]
                .as_array()
                .is_some_and(|ps| ps.iter().any(|p| p["id"].as_i64() == input.quality_id)))
    {
        return Err(AppError::BadRequest(
            "Select a root folder and quality profile from this instance.".into(),
        ));
    }
    let secret = if service == "qbittorrent" {
        json!([input.username, c.secret]).to_string()
    } else {
        c.secret
    };
    let encrypted = seal(&key, &format!("{service}:{}", c.base), &secret)?;
    sqlx::query("INSERT INTO integrations VALUES($1,$2,$3,$4,$5) ON CONFLICT(service) DO UPDATE SET endpoint=$2,credential=$3,root_path=$4,quality_id=$5").bind(service).bind(c.base).bind(encrypted).bind(input.root_path).bind(input.quality_id).execute(&s.pool).await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn remove(
    State(s): State<AppState>,
    _: AdminUser,
    Path(service): Path<String>,
) -> Result<StatusCode, AppError> {
    sqlx::query("DELETE FROM integrations WHERE service=$1")
        .bind(service)
        .execute(&s.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn check(
    State(s): State<AppState>,
    _: AdminUser,
    Path(service): Path<String>,
) -> Result<Json<Value>, AppError> {
    let (connection, username) = saved(&s.pool, &service).await?;
    Ok(Json(
        connection.inspect(&service, username.as_deref()).await?,
    ))
}
pub(crate) async fn saved(
    pool: &parlour_db::PgPool,
    service: &str,
) -> Result<(Connection, Option<String>), AppError> {
    let (base, data): (String, Vec<u8>) =
        sqlx::query_as("SELECT endpoint,credential FROM integrations WHERE service=$1")
            .bind(service)
            .fetch_optional(pool)
            .await?
            .ok_or_else(|| AppError::NotFound("Connection not configured".into()))?;
    let secret = unseal(&key()?, &format!("{service}:{base}"), data)?;
    let (username, secret): (Option<String>, String) = if service == "qbittorrent" {
        serde_json::from_str(&secret).map_err(|_| key_error())?
    } else {
        (None, secret)
    };
    Ok((Connection::new(&base, secret)?, username))
}
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/admin/integrations", get(list))
        .route(
            "/api/v1/admin/integrations/{service}",
            get(check).put(save).delete(remove),
        )
        .route(
            "/api/v1/admin/integrations/{service}/test",
            axum::routing::post(test),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credentials_are_bound_to_the_destination() {
        let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &[7; 32]).unwrap());
        let encrypted = seal(&key, "sonarr:http://one", "fixture").unwrap();
        assert_ne!(
            encrypted,
            seal(&key, "sonarr:http://one", "fixture").unwrap()
        );
        assert!(unseal(&key, "sonarr:http://two", encrypted.clone()).is_err());
        assert_eq!(
            unseal(&key, "sonarr:http://one", encrypted).unwrap(),
            "fixture"
        );
    }
    #[tokio::test]
    async fn checks_identity_before_mapping() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/proxy", listener.local_addr().unwrap());
        let app = Router::new()
            .route(
                "/proxy/api/v3/system/status",
                get(|headers: axum::http::HeaderMap| async move {
                    assert_eq!(headers["x-api-key"], "fixture");
                    Json(json!({"appName":"Sonarr","version":"4.0"}))
                }),
            )
            .route(
                "/proxy/api/v3/rootfolder",
                get(|| async { Json(json!([{"path":"/shows"}])) }),
            )
            .route(
                "/proxy/api/v3/qualityprofile",
                get(|| async { Json(json!([{"id":8,"name":"HD"}])) }),
            );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let c = Connection::new(&url, "fixture".into()).unwrap();
        assert!(c.inspect("radarr", None).await.is_err());
        let options = c.inspect("sonarr", None).await.unwrap();
        assert_eq!(options["roots"][0], "/shows");
        assert_eq!(options["profiles"][0]["id"], 8);
        server.abort();
    }
}
