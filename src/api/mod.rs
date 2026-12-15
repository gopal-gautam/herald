//! HTTP routes.

mod applications;
mod clients;
mod messages;
mod stream;
mod system;
mod users;

use axum::{
    http::{header, HeaderName, HeaderValue, Method},
    routing::{delete, get, post, put},
    Router,
};
use serde::Deserialize;
use tower_http::{cors::CorsLayer, trace::TraceLayer};

use crate::{error::AppError, AppState};

pub fn router(state: AppState) -> Router {
    let cors = cors_layer(&state.config.cors_origins);
    Router::new()
        .route("/", get(system::ui))
        .route("/health", get(system::health))
        .route("/version", get(system::version))
        .route("/metrics", get(system::metrics))
        .route("/message", post(messages::create).get(messages::list).delete(messages::delete_all))
        .route("/message/{id}", delete(messages::delete_one))
        .route("/application", get(applications::list).post(applications::create))
        .route("/application/{id}", get(applications::get).put(applications::update).delete(applications::delete))
        .route("/application/{id}/token", post(applications::rotate_token))
        .route("/application/{id}/message", get(messages::list_for_app).delete(messages::delete_for_app))
        .route("/client", get(clients::list).post(clients::create))
        .route("/client/{id}", put(clients::update).delete(clients::delete))
        .route("/current/user", get(users::current))
        .route("/current/user/password", post(users::change_password))
        .route("/user", get(users::list).post(users::create))
        .route("/user/{id}", get(users::get).put(users::update).delete(users::delete))
        .route("/stream", get(stream::websocket))
        .route("/stream/sse", get(stream::sse))
        .layer(TraceLayer::new_for_http())
        .layer(cors)
        .with_state(state)
}

fn cors_layer(origins: &[String]) -> CorsLayer {
    let layer =
        CorsLayer::new().allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE]).allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            HeaderName::from_static(crate::auth::TOKEN_HEADER),
            HeaderName::from_static("x-title"),
            HeaderName::from_static("x-priority"),
        ]);
    if origins.iter().any(|o| o == "*") {
        layer.allow_origin(tower_http::cors::Any)
    } else {
        let list: Vec<HeaderValue> = origins.iter().filter_map(|o| o.parse().ok()).collect();
        layer.allow_origin(list)
    }
}

/// Request body helper: rejects malformed JSON with a consistent error.
pub(crate) fn parse_json<T: for<'de> Deserialize<'de>>(body: &[u8]) -> Result<T, AppError> {
    serde_json::from_slice(body).map_err(|e| AppError::bad_request(format!("invalid JSON body: {e}")))
}

pub(crate) fn require_name(name: &str, what: &str) -> Result<String, AppError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request(format!("{what} must not be empty")));
    }
    if name.len() > 200 {
        return Err(AppError::bad_request(format!("{what} must be at most 200 characters")));
    }
    Ok(name.to_owned())
}

pub(crate) fn check_priority(p: i64) -> Result<i64, AppError> {
    use crate::models::{MAX_PRIORITY, MIN_PRIORITY};
    if (MIN_PRIORITY..=MAX_PRIORITY).contains(&p) {
        Ok(p)
    } else {
        Err(AppError::bad_request(format!("priority must be between {MIN_PRIORITY} and {MAX_PRIORITY}")))
    }
}
