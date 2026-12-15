use axum::{
    extract::State,
    http::{header, StatusCode},
    response::{Html, IntoResponse},
    Json,
};
use serde_json::json;

use crate::AppState;

static UI: &str = include_str!("../../ui/index.html");

pub async fn ui() -> Html<&'static str> {
    Html(UI)
}

pub async fn health(State(state): State<AppState>) -> impl IntoResponse {
    match state.db.ping().await {
        Ok(()) => (StatusCode::OK, Json(json!({ "health": "green", "database": "green" }))),
        Err(e) => {
            tracing::error!(error = %e, "database health check failed");
            (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "health": "red", "database": "red" })))
        }
    }
}

pub async fn version() -> Json<serde_json::Value> {
    Json(json!({ "name": env!("CARGO_PKG_NAME"), "version": env!("CARGO_PKG_VERSION") }))
}

pub async fn metrics(State(state): State<AppState>) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/plain; version=0.0.4")], state.metrics.render(state.hub.connected_users()))
}
