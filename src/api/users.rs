use axum::{
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;

use super::{parse_json, require_name};
use crate::{
    auth::{Admin, Principal},
    error::{AppError, Result},
    hub::HubEvent,
    models::User,
    token, AppState,
};

const MIN_PASSWORD: usize = 8;

#[derive(Deserialize)]
struct CreateUser {
    name: String,
    password: String,
    #[serde(default)]
    admin: bool,
}

#[derive(Deserialize)]
struct UpdateUser {
    name: Option<String>,
    password: Option<String>,
    admin: Option<bool>,
}

#[derive(Deserialize)]
struct PasswordChange {
    password: String,
}

async fn hash(password: String) -> Result<String> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(AppError::bad_request(format!("password must be at least {MIN_PASSWORD} characters")));
    }
    tokio::task::spawn_blocking(move || token::hash_password(&password))
        .await
        .map_err(|e| AppError::Internal(e.into()))?
        .map_err(AppError::Internal)
}

pub async fn current(p: Principal) -> Json<User> {
    Json(p.user)
}

pub async fn change_password(State(state): State<AppState>, p: Principal, body: Bytes) -> Result<StatusCode> {
    let req: PasswordChange = parse_json(&body)?;
    let h = hash(req.password).await?;
    state.db.update_user(p.user.id, None, Some(&h), None).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list(State(state): State<AppState>, _: Admin) -> Result<Json<Vec<User>>> {
    Ok(Json(state.db.users().await?))
}

pub async fn get(State(state): State<AppState>, _: Admin, Path(id): Path<i64>) -> Result<Json<User>> {
    state.db.user(id).await?.map(Json).ok_or_else(|| AppError::not_found("user"))
}

/// Admins can create any user. With registration enabled, anonymous callers can create non-admin users.
pub async fn create(
    State(state): State<AppState>,
    caller: Option<Principal>,
    body: Bytes,
) -> Result<(StatusCode, Json<User>)> {
    let req: CreateUser = parse_json(&body)?;
    let is_admin = caller.as_ref().is_some_and(|p| p.user.admin);
    if !is_admin {
        if !state.config.registration {
            return Err(match caller {
                Some(_) => AppError::forbidden("admin privileges required"),
                None => AppError::unauthorized("authentication required"),
            });
        }
        if req.admin {
            return Err(AppError::forbidden("only admins can create admin users"));
        }
    }
    let name = require_name(&req.name, "name")?;
    let h = hash(req.password).await?;
    let user = state.db.create_user(&name, &h, req.admin).await?;
    Ok((StatusCode::CREATED, Json(user)))
}

pub async fn update(
    State(state): State<AppState>,
    Admin(admin): Admin,
    Path(id): Path<i64>,
    body: Bytes,
) -> Result<Json<User>> {
    let req: UpdateUser = parse_json(&body)?;
    let existing = state.db.user(id).await?.ok_or_else(|| AppError::not_found("user"))?;
    if existing.admin && req.admin == Some(false) && state.db.admin_count().await? <= 1 {
        return Err(AppError::bad_request("cannot remove admin rights from the last admin"));
    }
    if id == admin.user.id && req.admin == Some(false) {
        return Err(AppError::bad_request("you cannot remove your own admin rights"));
    }
    let name = req.name.as_deref().map(|n| require_name(n, "name")).transpose()?;
    let h = match req.password {
        Some(p) => Some(hash(p).await?),
        None => None,
    };
    state
        .db
        .update_user(id, name.as_deref(), h.as_deref(), req.admin)
        .await?
        .map(Json)
        .ok_or_else(|| AppError::not_found("user"))
}

pub async fn delete(State(state): State<AppState>, Admin(admin): Admin, Path(id): Path<i64>) -> Result<StatusCode> {
    if id == admin.user.id {
        return Err(AppError::bad_request("you cannot delete yourself"));
    }
    if !state.db.delete_user(id).await? {
        return Err(AppError::not_found("user"));
    }
    state.hub.publish(id, HubEvent::UserDeleted);
    Ok(StatusCode::NO_CONTENT)
}
