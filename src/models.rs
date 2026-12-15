//! Domain models shared by the database layer and the HTTP API.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Lowest accepted message priority.
pub const MIN_PRIORITY: i64 = 0;
/// Highest accepted message priority.
pub const MAX_PRIORITY: i64 = 10;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub admin: bool,
    pub created_at: DateTime<Utc>,
}

/// A message producer. Holds an `app_` token used to publish messages.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Application {
    pub id: i64,
    #[serde(skip)]
    pub user_id: i64,
    pub name: String,
    pub description: String,
    pub default_priority: i64,
    pub created_at: DateTime<Utc>,
    pub last_used: Option<DateTime<Utc>>,
    /// Only present right after creation or token rotation; tokens are stored hashed.
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

/// A message consumer (phone, browser, CLI...). Holds a `cli_` token used to read and stream messages.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Client {
    pub id: i64,
    #[serde(skip)]
    pub user_id: i64,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub last_used: Option<DateTime<Utc>>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Message {
    pub id: i64,
    pub app_id: i64,
    pub title: String,
    pub message: String,
    pub priority: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extras: Option<Value>,
    pub date: DateTime<Utc>,
}

#[derive(Debug, sqlx::FromRow)]
pub(crate) struct MessageRow {
    pub id: i64,
    pub app_id: i64,
    pub title: String,
    pub message: String,
    pub priority: i64,
    pub extras: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl From<MessageRow> for Message {
    fn from(r: MessageRow) -> Self {
        Self {
            id: r.id,
            app_id: r.app_id,
            title: r.title,
            message: r.message,
            priority: r.priority,
            extras: r.extras.and_then(|e| serde_json::from_str(&e).ok()),
            date: r.created_at,
        }
    }
}

/// Query parameters accepted by the message listing endpoints.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct MessageQuery {
    /// Maximum number of messages to return (1-200, default 50).
    pub limit: Option<i64>,
    /// Return only messages with an id lower than this (cursor from `paging.next`).
    pub since: Option<i64>,
    /// Case-insensitive substring search over title and body.
    pub q: Option<String>,
    /// Return only messages with at least this priority.
    pub min_priority: Option<i64>,
}

impl MessageQuery {
    pub fn effective_limit(&self) -> i64 {
        self.limit.unwrap_or(50).clamp(1, 200)
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Paging {
    pub size: usize,
    pub limit: i64,
    pub since: Option<i64>,
    /// Pass as `since` to fetch the next (older) page. `null` when there are no more messages.
    pub next: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PagedMessages {
    pub messages: Vec<Message>,
    pub paging: Paging,
}
