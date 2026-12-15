use axum::{
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;

use super::{parse_json, require_name};
use crate::{
    auth::Principal,
    error::{AppError, Result},
    hub::HubEvent,
    models::Client,
    token, AppState,
};

#[derive(Deserialize)]
struct ClientBody {
    name: String,
}

pub async fn list(State(state): State<AppState>, p: Principal) -> Result<Json<Vec<Client>>> {
    Ok(Json(state.db.clients(p.user.id).await?))
}

pub async fn create(State(state): State<AppState>, p: Principal, body: Bytes) -> Result<(StatusCode, Json<Client>)> {
    let req: ClientBody = parse_json(&body)?;
    let name = require_name(&req.name, "name")?;
    let tok = token::generate(token::CLIENT_PREFIX);
    let mut client = state.db.create_client(p.user.id, &name, &token::hash(&tok)).await?;
    client.token = Some(tok);
    Ok((StatusCode::CREATED, Json(client)))
}

pub async fn update(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
    body: Bytes,
) -> Result<Json<Client>> {
    let req: ClientBody = parse_json(&body)?;
    let name = require_name(&req.name, "name")?;
    state.db.update_client(p.user.id, id, &name).await?.map(Json).ok_or_else(|| AppError::not_found("client"))
}

/// Deletes a client and closes every stream that was opened with its token.
pub async fn delete(State(state): State<AppState>, p: Principal, Path(id): Path<i64>) -> Result<StatusCode> {
    if state.db.delete_client(p.user.id, id).await? {
        state.hub.publish(p.user.id, HubEvent::ClientRevoked(id));
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::not_found("client"))
    }
}
