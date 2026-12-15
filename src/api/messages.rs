use std::sync::atomic::Ordering;

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    Json,
};
use serde::Deserialize;
use serde_json::Value;

use super::check_priority;
use crate::{
    auth::{AppAuth, Principal},
    error::{AppError, Result},
    hub::HubEvent,
    models::{Message, MessageQuery, PagedMessages, Paging},
    AppState,
};

const MAX_TITLE: usize = 250;
const MAX_MESSAGE: usize = 64 * 1024;

#[derive(Debug, Default, Deserialize)]
struct JsonInput {
    title: Option<String>,
    message: Option<String>,
    priority: Option<i64>,
    extras: Option<Value>,
}

#[derive(Debug, Default, Deserialize)]
pub struct ParamInput {
    title: Option<String>,
    message: Option<String>,
    priority: Option<String>,
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

fn parse_priority(s: &str) -> Result<i64> {
    s.trim().parse().map_err(|_| AppError::bad_request("priority must be an integer"))
}

/// Publishes a message. Accepts several body styles so it is trivial to call from scripts:
///
/// * `application/json`: `{"title", "message", "priority", "extras"}`
/// * `application/x-www-form-urlencoded`: `title=..&message=..&priority=..`
/// * anything else (e.g. `text/plain`): the raw body is the message
///
/// `title`/`priority` may also come from query parameters or `X-Title`/`X-Priority` headers.
pub async fn create(
    State(state): State<AppState>,
    AppAuth(app): AppAuth,
    Query(params): Query<ParamInput>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Message>> {
    let content_type = header_str(&headers, header::CONTENT_TYPE.as_str()).unwrap_or("").to_ascii_lowercase();
    let raw_body = || String::from_utf8(body.to_vec()).map_err(|_| AppError::bad_request("body must be UTF-8"));

    let mut input = if content_type.starts_with("application/json") {
        super::parse_json::<JsonInput>(&body)?
    } else if content_type.starts_with("application/x-www-form-urlencoded") {
        let form: ParamInput = serde_urlencoded::from_bytes(&body).unwrap_or_default();
        if form.message.is_none() && form.title.is_none() && form.priority.is_none() {
            // e.g. `curl -d "backup finished"`: treat the whole body as the message.
            JsonInput { message: Some(raw_body()?), ..Default::default() }
        } else {
            JsonInput {
                title: form.title,
                message: form.message,
                priority: form.priority.as_deref().map(parse_priority).transpose()?,
                extras: None,
            }
        }
    } else {
        JsonInput { message: Some(raw_body()?).filter(|s| !s.is_empty()), ..Default::default() }
    };

    // Fallbacks from query parameters and headers.
    input.message = input.message.or(params.message);
    input.title = input.title.or(params.title).or_else(|| header_str(&headers, "x-title").map(str::to_owned));
    if input.priority.is_none() {
        if let Some(p) = params.priority.as_deref().or_else(|| header_str(&headers, "x-priority")) {
            input.priority = Some(parse_priority(p)?);
        }
    }

    let message =
        input.message.filter(|m| !m.trim().is_empty()).ok_or_else(|| AppError::bad_request("message is required"))?;
    if message.len() > MAX_MESSAGE {
        return Err(AppError::bad_request(format!("message must be at most {MAX_MESSAGE} bytes")));
    }
    let title = input.title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| app.name.clone());
    if title.len() > MAX_TITLE {
        return Err(AppError::bad_request(format!("title must be at most {MAX_TITLE} bytes")));
    }
    let priority = check_priority(input.priority.unwrap_or(app.default_priority))?;
    if let Some(extras) = &input.extras {
        if !extras.is_object() {
            return Err(AppError::bad_request("extras must be a JSON object"));
        }
    }

    if let Err(retry) = state.limiter.check(app.id) {
        state.metrics.rate_limited.fetch_add(1, Ordering::Relaxed);
        return Err(AppError::RateLimited(retry));
    }

    let msg = state.db.insert_message(app.id, &title, &message, priority, input.extras.as_ref()).await?;
    state.metrics.messages_published.fetch_add(1, Ordering::Relaxed);
    let delivered = state.hub.publish(app.user_id, HubEvent::message(msg.clone()));
    tracing::debug!(id = msg.id, app = app.id, delivered, "message published");
    Ok(Json(msg))
}

async fn paged(state: &AppState, user_id: i64, app_id: Option<i64>, q: MessageQuery) -> Result<Json<PagedMessages>> {
    let limit = q.effective_limit();
    let mut messages = state.db.messages(user_id, app_id, &q).await?;
    let next = if messages.len() as i64 > limit {
        messages.truncate(limit as usize);
        messages.last().map(|m| m.id)
    } else {
        None
    };
    Ok(Json(PagedMessages { paging: Paging { size: messages.len(), limit, since: q.since, next }, messages }))
}

pub async fn list(
    State(state): State<AppState>,
    p: Principal,
    Query(q): Query<MessageQuery>,
) -> Result<Json<PagedMessages>> {
    paged(&state, p.user.id, None, q).await
}

pub async fn list_for_app(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
    Query(q): Query<MessageQuery>,
) -> Result<Json<PagedMessages>> {
    state.db.application(p.user.id, id).await?.ok_or_else(|| AppError::not_found("application"))?;
    paged(&state, p.user.id, Some(id), q).await
}

pub async fn delete_one(State(state): State<AppState>, p: Principal, Path(id): Path<i64>) -> Result<StatusCode> {
    if state.db.delete_message(p.user.id, id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::not_found("message"))
    }
}

pub async fn delete_all(State(state): State<AppState>, p: Principal) -> Result<StatusCode> {
    state.db.delete_messages(p.user.id, None).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete_for_app(State(state): State<AppState>, p: Principal, Path(id): Path<i64>) -> Result<StatusCode> {
    state.db.application(p.user.id, id).await?.ok_or_else(|| AppError::not_found("application"))?;
    state.db.delete_messages(p.user.id, Some(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
