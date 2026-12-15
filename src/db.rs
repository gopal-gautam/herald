//! SQLite persistence layer.

use std::{str::FromStr, time::Duration};

use chrono::{DateTime, Utc};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
    QueryBuilder, Sqlite, SqlitePool,
};

use crate::models::{Application, Client, Message, MessageQuery, MessageRow, User};

type Result<T> = std::result::Result<T, sqlx::Error>;

/// `last_used` columns are only refreshed when older than this, avoiding a write on every request.
const TOUCH_INTERVAL_SECS: i64 = 60;

const APP_COLS: &str = "id, user_id, name, description, default_priority, created_at, last_used";
const CLIENT_COLS: &str = "id, user_id, name, created_at, last_used";
const MSG_COLS: &str = "m.id, m.app_id, m.title, m.message, m.priority, m.extras, m.created_at";

#[derive(Clone)]
pub struct Db {
    pub pool: SqlitePool,
}

impl Db {
    /// Opens (creating if necessary) the database and runs pending migrations.
    pub async fn connect(path: &str) -> anyhow::Result<Self> {
        let memory = path == ":memory:";
        let opts = if memory {
            SqliteConnectOptions::from_str("sqlite::memory:")?
        } else {
            SqliteConnectOptions::new()
                .filename(path)
                .create_if_missing(true)
                .journal_mode(SqliteJournalMode::Wal)
                .synchronous(SqliteSynchronous::Normal)
        }
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));

        // An in-memory database lives inside a single connection, so pin exactly one.
        let pool = if memory {
            SqlitePoolOptions::new().max_connections(1).min_connections(1).idle_timeout(None).max_lifetime(None)
        } else {
            SqlitePoolOptions::new().max_connections(8)
        }
        .connect_with(opts)
        .await?;

        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Self { pool })
    }

    pub async fn ping(&self) -> Result<()> {
        sqlx::query("SELECT 1").execute(&self.pool).await.map(|_| ())
    }

    // ----- users -----------------------------------------------------------------------------

    pub async fn user_count(&self) -> Result<i64> {
        sqlx::query_scalar("SELECT COUNT(*) FROM users").fetch_one(&self.pool).await
    }

    pub async fn admin_count(&self) -> Result<i64> {
        sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE admin = 1").fetch_one(&self.pool).await
    }

    pub async fn create_user(&self, name: &str, pass_hash: &str, admin: bool) -> Result<User> {
        sqlx::query_as(
            "INSERT INTO users (name, pass_hash, admin, created_at) VALUES (?, ?, ?, ?)
             RETURNING id, name, admin, created_at",
        )
        .bind(name)
        .bind(pass_hash)
        .bind(admin)
        .bind(Utc::now())
        .fetch_one(&self.pool)
        .await
    }

    pub async fn user(&self, id: i64) -> Result<Option<User>> {
        sqlx::query_as("SELECT id, name, admin, created_at FROM users WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
    }

    /// Returns the user together with its password hash.
    pub async fn user_credentials(&self, name: &str) -> Result<Option<(User, String)>> {
        let row: Option<(i64, String, bool, DateTime<Utc>, String)> =
            sqlx::query_as("SELECT id, name, admin, created_at, pass_hash FROM users WHERE name = ?")
                .bind(name)
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.map(|(id, name, admin, created_at, hash)| (User { id, name, admin, created_at }, hash)))
    }

    pub async fn users(&self) -> Result<Vec<User>> {
        sqlx::query_as("SELECT id, name, admin, created_at FROM users ORDER BY id").fetch_all(&self.pool).await
    }

    pub async fn update_user(
        &self,
        id: i64,
        name: Option<&str>,
        pass_hash: Option<&str>,
        admin: Option<bool>,
    ) -> Result<Option<User>> {
        sqlx::query_as(
            "UPDATE users SET name = COALESCE(?, name), pass_hash = COALESCE(?, pass_hash),
             admin = COALESCE(?, admin) WHERE id = ? RETURNING id, name, admin, created_at",
        )
        .bind(name)
        .bind(pass_hash)
        .bind(admin)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
    }

    pub async fn delete_user(&self, id: i64) -> Result<bool> {
        let r = sqlx::query("DELETE FROM users WHERE id = ?").bind(id).execute(&self.pool).await?;
        Ok(r.rows_affected() > 0)
    }

    // ----- applications ----------------------------------------------------------------------

    pub async fn create_application(
        &self,
        user_id: i64,
        name: &str,
        description: &str,
        default_priority: i64,
        token_hash: &str,
    ) -> Result<Application> {
        sqlx::query_as(&format!(
            "INSERT INTO applications (user_id, token_hash, name, description, default_priority, created_at)
             VALUES (?, ?, ?, ?, ?, ?) RETURNING {APP_COLS}"
        ))
        .bind(user_id)
        .bind(token_hash)
        .bind(name)
        .bind(description)
        .bind(default_priority)
        .bind(Utc::now())
        .fetch_one(&self.pool)
        .await
    }

    pub async fn applications(&self, user_id: i64) -> Result<Vec<Application>> {
        sqlx::query_as(&format!("SELECT {APP_COLS} FROM applications WHERE user_id = ? ORDER BY id"))
            .bind(user_id)
            .fetch_all(&self.pool)
            .await
    }

    pub async fn application(&self, user_id: i64, id: i64) -> Result<Option<Application>> {
        sqlx::query_as(&format!("SELECT {APP_COLS} FROM applications WHERE user_id = ? AND id = ?"))
            .bind(user_id)
            .bind(id)
            .fetch_optional(&self.pool)
            .await
    }

    pub async fn application_by_token(&self, token_hash: &str) -> Result<Option<Application>> {
        sqlx::query_as(&format!("SELECT {APP_COLS} FROM applications WHERE token_hash = ?"))
            .bind(token_hash)
            .fetch_optional(&self.pool)
            .await
    }

    pub async fn update_application(
        &self,
        user_id: i64,
        id: i64,
        name: Option<&str>,
        description: Option<&str>,
        default_priority: Option<i64>,
    ) -> Result<Option<Application>> {
        sqlx::query_as(&format!(
            "UPDATE applications SET name = COALESCE(?, name), description = COALESCE(?, description),
             default_priority = COALESCE(?, default_priority) WHERE user_id = ? AND id = ? RETURNING {APP_COLS}"
        ))
        .bind(name)
        .bind(description)
        .bind(default_priority)
        .bind(user_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
    }

    pub async fn set_application_token(&self, user_id: i64, id: i64, token_hash: &str) -> Result<Option<Application>> {
        sqlx::query_as(&format!(
            "UPDATE applications SET token_hash = ? WHERE user_id = ? AND id = ? RETURNING {APP_COLS}"
        ))
        .bind(token_hash)
        .bind(user_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
    }

    pub async fn delete_application(&self, user_id: i64, id: i64) -> Result<bool> {
        let r = sqlx::query("DELETE FROM applications WHERE user_id = ? AND id = ?")
            .bind(user_id)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    pub async fn touch_application(&self, id: i64) -> Result<()> {
        self.touch("applications", id).await
    }

    // ----- clients ---------------------------------------------------------------------------

    pub async fn create_client(&self, user_id: i64, name: &str, token_hash: &str) -> Result<Client> {
        sqlx::query_as(&format!(
            "INSERT INTO clients (user_id, token_hash, name, created_at) VALUES (?, ?, ?, ?) RETURNING {CLIENT_COLS}"
        ))
        .bind(user_id)
        .bind(token_hash)
        .bind(name)
        .bind(Utc::now())
        .fetch_one(&self.pool)
        .await
    }

    pub async fn clients(&self, user_id: i64) -> Result<Vec<Client>> {
        sqlx::query_as(&format!("SELECT {CLIENT_COLS} FROM clients WHERE user_id = ? ORDER BY id"))
            .bind(user_id)
            .fetch_all(&self.pool)
            .await
    }

    pub async fn client_by_token(&self, token_hash: &str) -> Result<Option<Client>> {
        sqlx::query_as(&format!("SELECT {CLIENT_COLS} FROM clients WHERE token_hash = ?"))
            .bind(token_hash)
            .fetch_optional(&self.pool)
            .await
    }

    pub async fn update_client(&self, user_id: i64, id: i64, name: &str) -> Result<Option<Client>> {
        sqlx::query_as(&format!("UPDATE clients SET name = ? WHERE user_id = ? AND id = ? RETURNING {CLIENT_COLS}"))
            .bind(name)
            .bind(user_id)
            .bind(id)
            .fetch_optional(&self.pool)
            .await
    }

    pub async fn delete_client(&self, user_id: i64, id: i64) -> Result<bool> {
        let r = sqlx::query("DELETE FROM clients WHERE user_id = ? AND id = ?")
            .bind(user_id)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    pub async fn touch_client(&self, id: i64) -> Result<()> {
        self.touch("clients", id).await
    }

    async fn touch(&self, table: &str, id: i64) -> Result<()> {
        let now = Utc::now();
        let threshold = now - chrono::Duration::seconds(TOUCH_INTERVAL_SECS);
        sqlx::query(&format!("UPDATE {table} SET last_used = ? WHERE id = ? AND (last_used IS NULL OR last_used < ?)"))
            .bind(now)
            .bind(id)
            .bind(threshold)
            .execute(&self.pool)
            .await
            .map(|_| ())
    }

    // ----- messages --------------------------------------------------------------------------

    pub async fn insert_message(
        &self,
        app_id: i64,
        title: &str,
        message: &str,
        priority: i64,
        extras: Option<&serde_json::Value>,
    ) -> Result<Message> {
        let extras = extras.map(|v| v.to_string());
        let row: MessageRow = sqlx::query_as(
            "INSERT INTO messages (app_id, title, message, priority, extras, created_at) VALUES (?, ?, ?, ?, ?, ?)
             RETURNING id, app_id, title, message, priority, extras, created_at",
        )
        .bind(app_id)
        .bind(title)
        .bind(message)
        .bind(priority)
        .bind(extras)
        .bind(Utc::now())
        .fetch_one(&self.pool)
        .await?;
        Ok(row.into())
    }

    /// Lists a user's messages, newest first, using keyset pagination.
    /// Fetches one extra row so the caller can tell whether another page exists.
    pub async fn messages(&self, user_id: i64, app_id: Option<i64>, q: &MessageQuery) -> Result<Vec<Message>> {
        let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(format!(
            "SELECT {MSG_COLS} FROM messages m JOIN applications a ON a.id = m.app_id WHERE a.user_id = "
        ));
        qb.push_bind(user_id);
        if let Some(app_id) = app_id {
            qb.push(" AND m.app_id = ").push_bind(app_id);
        }
        if let Some(since) = q.since.filter(|s| *s > 0) {
            qb.push(" AND m.id < ").push_bind(since);
        }
        if let Some(p) = q.min_priority {
            qb.push(" AND m.priority >= ").push_bind(p);
        }
        if let Some(term) = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let pattern = format!("%{}%", escape_like(term));
            qb.push(" AND (m.title LIKE ")
                .push_bind(pattern.clone())
                .push(" ESCAPE '\\' OR m.message LIKE ")
                .push_bind(pattern)
                .push(" ESCAPE '\\')");
        }
        qb.push(" ORDER BY m.id DESC LIMIT ").push_bind(q.effective_limit() + 1);
        let rows: Vec<MessageRow> = qb.build_query_as().fetch_all(&self.pool).await?;
        Ok(rows.into_iter().map(Message::from).collect())
    }

    /// Messages newer than `after_id`, oldest first. Used to replay missed messages to streams.
    pub async fn messages_after(&self, user_id: i64, after_id: i64, limit: i64) -> Result<Vec<Message>> {
        let rows: Vec<MessageRow> = sqlx::query_as(&format!(
            "SELECT {MSG_COLS} FROM messages m JOIN applications a ON a.id = m.app_id
             WHERE a.user_id = ? AND m.id > ? ORDER BY m.id ASC LIMIT ?"
        ))
        .bind(user_id)
        .bind(after_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Message::from).collect())
    }

    pub async fn delete_message(&self, user_id: i64, id: i64) -> Result<bool> {
        let r = sqlx::query(
            "DELETE FROM messages WHERE id = ? AND app_id IN (SELECT id FROM applications WHERE user_id = ?)",
        )
        .bind(id)
        .bind(user_id)
        .execute(&self.pool)
        .await?;
        Ok(r.rows_affected() > 0)
    }

    pub async fn delete_messages(&self, user_id: i64, app_id: Option<i64>) -> Result<u64> {
        let r = match app_id {
            Some(app_id) => sqlx::query(
                "DELETE FROM messages WHERE app_id IN (SELECT id FROM applications WHERE user_id = ? AND id = ?)",
            )
            .bind(user_id)
            .bind(app_id),
            None => sqlx::query("DELETE FROM messages WHERE app_id IN (SELECT id FROM applications WHERE user_id = ?)")
                .bind(user_id),
        }
        .execute(&self.pool)
        .await?;
        Ok(r.rows_affected())
    }

    /// Deletes messages created before `cutoff`.
    pub async fn prune_older_than(&self, cutoff: DateTime<Utc>) -> Result<u64> {
        let r = sqlx::query("DELETE FROM messages WHERE created_at < ?").bind(cutoff).execute(&self.pool).await?;
        Ok(r.rows_affected())
    }

    /// Keeps only the newest `max` messages of every application.
    pub async fn prune_excess(&self, max: i64) -> Result<u64> {
        let r = sqlx::query(
            "DELETE FROM messages WHERE id IN (
                SELECT id FROM (
                    SELECT id, ROW_NUMBER() OVER (PARTITION BY app_id ORDER BY id DESC) AS rn FROM messages
                ) WHERE rn > ?
            )",
        )
        .bind(max)
        .execute(&self.pool)
        .await?;
        Ok(r.rows_affected())
    }
}

fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::escape_like;

    #[test]
    fn like_wildcards_are_escaped() {
        assert_eq!(escape_like("50%_off\\"), "50\\%\\_off\\\\");
        assert_eq!(escape_like("plain"), "plain");
    }
}
