use axum::{
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;

use super::{check_priority, parse_json, require_name};
use crate::{
    auth::Principal,
    error::{AppError, Result},
    models::Application,
    token, AppState,
};

#[derive(Deserialize)]
struct CreateApp {
    name: String,
    #[serde(default)]
    description: String,
    default_priority: Option<i64>,
}

#[derive(Deserialize)]
struct UpdateApp {
    name: Option<String>,
    description: Option<String>,
    default_priority: Option<i64>,
}

pub async fn list(State(state): State<AppState>, p: Principal) -> Result<Json<Vec<Application>>> {
    Ok(Json(state.db.applications(p.user.id).await?))
}

pub async fn get(State(state): State<AppState>, p: Principal, Path(id): Path<i64>) -> Result<Json<Application>> {
    state.db.application(p.user.id, id).await?.map(Json).ok_or_else(|| AppError::not_found("application"))
}

pub async fn create(
    State(state): State<AppState>,
    p: Principal,
    body: Bytes,
) -> Result<(StatusCode, Json<Application>)> {
    let req: CreateApp = parse_json(&body)?;
    let name = require_name(&req.name, "name")?;
    let priority = check_priority(req.default_priority.unwrap_or(5))?;
    let tok = token::generate(token::APP_PREFIX);
    let mut app =
        state.db.create_application(p.user.id, &name, req.description.trim(), priority, &token::hash(&tok)).await?;
    app.token = Some(tok);
    Ok((StatusCode::CREATED, Json(app)))
}

pub async fn update(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
    body: Bytes,
) -> Result<Json<Application>> {
    let req: UpdateApp = parse_json(&body)?;
    let name = req.name.as_deref().map(|n| require_name(n, "name")).transpose()?;
    let priority = req.default_priority.map(check_priority).transpose()?;
    state
        .db
        .update_application(p.user.id, id, name.as_deref(), req.description.as_deref().map(str::trim), priority)
        .await?
        .map(Json)
        .ok_or_else(|| AppError::not_found("application"))
}

/// Issues a new token, immediately invalidating the old one.
pub async fn rotate_token(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> Result<Json<Application>> {
    let tok = token::generate(token::APP_PREFIX);
    let mut app = state
        .db
        .set_application_token(p.user.id, id, &token::hash(&tok))
        .await?
        .ok_or_else(|| AppError::not_found("application"))?;
    app.token = Some(tok);
    Ok(Json(app))
}

pub async fn delete(State(state): State<AppState>, p: Principal, Path(id): Path<i64>) -> Result<StatusCode> {
    if state.db.delete_application(p.user.id, id).await? {
        state.limiter.forget(id);
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::not_found("application"))
    }
}
