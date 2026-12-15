//! Request authentication.
//!
//! * Applications authenticate with an `app_` token and may only publish messages.
//! * Clients authenticate with a `cli_` token, or a user with HTTP Basic credentials,
//!   and may read messages and manage their account.
//!
//! Tokens are accepted from the `X-Herald-Key` header, an `Authorization: Bearer` header
//! or a `token` query parameter (handy for WebSocket/EventSource clients).

use axum::{
    extract::{FromRequestParts, OptionalFromRequestParts},
    http::{header, request::Parts},
};
use base64::{engine::general_purpose::STANDARD, Engine};

use crate::{
    error::{AppError, Result},
    models::{Application, User},
    token, AppState,
};

pub const TOKEN_HEADER: &str = "x-herald-key";

/// An authenticated user, via client token or Basic credentials.
#[derive(Debug, Clone)]
pub struct Principal {
    pub user: User,
    /// The client used to authenticate, `None` for Basic auth.
    pub client_id: Option<i64>,
}

/// An authenticated admin user.
#[derive(Debug, Clone)]
pub struct Admin(pub Principal);

/// An authenticated application (publisher).
#[derive(Debug, Clone)]
pub struct AppAuth(pub Application);

fn token_from(parts: &Parts) -> Option<String> {
    if let Some(v) = parts.headers.get(TOKEN_HEADER).and_then(|v| v.to_str().ok()) {
        return Some(v.trim().to_owned());
    }
    if let Some(v) = parts.headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(t) = v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")) {
            return Some(t.trim().to_owned());
        }
    }
    parts.uri.query().and_then(|q| {
        serde_urlencoded::from_str::<Vec<(String, String)>>(q)
            .ok()?
            .into_iter()
            .find_map(|(k, v)| (k == "token").then_some(v))
    })
}

fn basic_from(parts: &Parts) -> Option<(String, String)> {
    let value = parts.headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let encoded = value.strip_prefix("Basic ").or_else(|| value.strip_prefix("basic "))?;
    let decoded = String::from_utf8(STANDARD.decode(encoded.trim()).ok()?).ok()?;
    let (user, pass) = decoded.split_once(':')?;
    Some((user.to_owned(), pass.to_owned()))
}

/// Verifies credentials off the async runtime (Argon2 is deliberately slow).
pub async fn verify_credentials(state: &AppState, name: &str, password: &str) -> Result<Option<User>> {
    let found = state.db.user_credentials(name).await?;
    let password = password.to_owned();
    let (user, hash) = match found {
        Some((user, hash)) => (Some(user), hash),
        None => (None, token::dummy_hash().to_owned()),
    };
    let ok = tokio::task::spawn_blocking(move || token::verify_password(&password, &hash))
        .await
        .map_err(|e| AppError::Internal(e.into()))?;
    Ok(user.filter(|_| ok))
}

async fn principal(parts: &Parts, state: &AppState) -> Result<Option<Principal>> {
    if let Some(tok) = token_from(parts) {
        if !tok.starts_with(token::CLIENT_PREFIX) {
            return Err(AppError::unauthorized("a client token (cli_...) is required for this endpoint"));
        }
        let client = state
            .db
            .client_by_token(&token::hash(&tok))
            .await?
            .ok_or_else(|| AppError::unauthorized("invalid client token"))?;
        state.db.touch_client(client.id).await?;
        let user =
            state.db.user(client.user_id).await?.ok_or_else(|| AppError::unauthorized("invalid client token"))?;
        return Ok(Some(Principal { user, client_id: Some(client.id) }));
    }
    if let Some((name, pass)) = basic_from(parts) {
        let user = verify_credentials(state, &name, &pass)
            .await?
            .ok_or_else(|| AppError::unauthorized("invalid username or password"))?;
        return Ok(Some(Principal { user, client_id: None }));
    }
    Ok(None)
}

impl FromRequestParts<AppState> for Principal {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self> {
        principal(parts, state).await?.ok_or_else(|| AppError::unauthorized("authentication required"))
    }
}

impl OptionalFromRequestParts<AppState> for Principal {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Option<Self>> {
        principal(parts, state).await
    }
}

impl FromRequestParts<AppState> for Admin {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self> {
        let p = <Principal as FromRequestParts<AppState>>::from_request_parts(parts, state).await?;
        if !p.user.admin {
            return Err(AppError::forbidden("admin privileges required"));
        }
        Ok(Admin(p))
    }
}

impl FromRequestParts<AppState> for AppAuth {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self> {
        let tok = token_from(parts).ok_or_else(|| AppError::unauthorized("an application token is required"))?;
        if !tok.starts_with(token::APP_PREFIX) {
            return Err(AppError::unauthorized("an application token (app_...) is required to publish"));
        }
        let app = state
            .db
            .application_by_token(&token::hash(&tok))
            .await?
            .ok_or_else(|| AppError::unauthorized("invalid application token"))?;
        state.db.touch_application(app.id).await?;
        Ok(AppAuth(app))
    }
}
