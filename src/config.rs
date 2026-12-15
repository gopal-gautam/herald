//! Server configuration, populated from CLI flags or `HERALD_*` environment variables.

use std::net::SocketAddr;

use clap::Args;

#[derive(Debug, Clone, Args)]
pub struct Config {
    /// Address the HTTP server binds to.
    #[arg(long, env = "HERALD_LISTEN", default_value = "0.0.0.0:8080")]
    pub listen: SocketAddr,

    /// Path to the SQLite database file (use `:memory:` for an ephemeral database).
    #[arg(long, env = "HERALD_DATABASE", default_value = "herald.db")]
    pub database: String,

    /// Name of the admin account created on first start.
    #[arg(long, env = "HERALD_ADMIN_USER", default_value = "admin")]
    pub admin_user: String,

    /// Password of the initial admin account. A random one is generated and logged if omitted.
    #[arg(long, env = "HERALD_ADMIN_PASSWORD", hide_env_values = true)]
    pub admin_password: Option<String>,

    /// Delete messages older than this many days (0 keeps messages forever).
    #[arg(long, env = "HERALD_RETENTION_DAYS", default_value_t = 0)]
    pub retention_days: u32,

    /// Keep at most this many messages per application (0 means unlimited).
    #[arg(long, env = "HERALD_MAX_MESSAGES_PER_APP", default_value_t = 0)]
    pub max_messages_per_app: u32,

    /// Maximum messages per minute an application may publish (0 disables rate limiting).
    #[arg(long, env = "HERALD_RATE_LIMIT", default_value_t = 120)]
    pub rate_limit_per_minute: u32,

    /// Comma separated list of allowed CORS origins (`*` allows any origin).
    #[arg(long, env = "HERALD_CORS_ORIGINS", value_delimiter = ',')]
    pub cors_origins: Vec<String>,

    /// Allow anyone to register a (non-admin) account via `POST /user`.
    #[arg(long, env = "HERALD_REGISTRATION", default_value_t = false)]
    pub registration: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            listen: "127.0.0.1:8080".parse().expect("valid address"),
            database: ":memory:".into(),
            admin_user: "admin".into(),
            admin_password: None,
            retention_days: 0,
            max_messages_per_app: 0,
            rate_limit_per_minute: 120,
            cors_origins: Vec::new(),
            registration: false,
        }
    }
}
