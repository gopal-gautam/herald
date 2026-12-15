//! Herald: a self-hosted push notification server.
//!
//! Applications publish messages over a simple REST API; clients receive them in real time
//! over WebSocket or Server-Sent Events, or page through history.

pub mod api;
pub mod auth;
pub mod cli;
pub mod config;
pub mod db;
pub mod error;
pub mod hub;
pub mod metrics;
pub mod models;
pub mod ratelimit;
pub mod retention;
pub mod token;

use std::sync::Arc;

use anyhow::Context;
use tokio::net::TcpListener;

pub use config::Config;
use db::Db;
use hub::Hub;
use metrics::Metrics;
use ratelimit::RateLimiter;

/// Shared state handed to every request handler.
#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub hub: Arc<Hub>,
    pub config: Arc<Config>,
    pub limiter: Arc<RateLimiter>,
    pub metrics: Arc<Metrics>,
}

impl AppState {
    /// Connects to the database, runs migrations and bootstraps the admin account.
    pub async fn new(config: Config) -> anyhow::Result<Self> {
        let db = Db::connect(&config.database).await.context("opening database")?;
        bootstrap_admin(&db, &config).await?;
        Ok(Self {
            db,
            hub: Arc::new(Hub::default()),
            limiter: Arc::new(RateLimiter::new(config.rate_limit_per_minute)),
            metrics: Arc::new(Metrics::default()),
            config: Arc::new(config),
        })
    }
}

async fn bootstrap_admin(db: &Db, config: &Config) -> anyhow::Result<()> {
    if db.user_count().await? > 0 {
        return Ok(());
    }
    let password = match &config.admin_password {
        Some(p) => p.clone(),
        None => {
            let p = token::random_string(20);
            tracing::warn!(
                user = %config.admin_user,
                password = %p,
                "created initial admin account with a generated password; change it after logging in"
            );
            p
        }
    };
    let hash = token::hash_password(&password)?;
    db.create_user(&config.admin_user, &hash, true).await?;
    tracing::info!(user = %config.admin_user, "initial admin account created");
    Ok(())
}

/// Runs the server until Ctrl+C / SIGTERM.
pub async fn serve(config: Config) -> anyhow::Result<()> {
    let listen = config.listen;
    let state = AppState::new(config).await?;
    retention::spawn(state.clone());

    let listener = TcpListener::bind(listen).await.with_context(|| format!("binding {listen}"))?;
    tracing::info!(address = %listener.local_addr()?, version = env!("CARGO_PKG_VERSION"), "herald is listening");

    let hub = state.hub.clone();
    axum::serve(listener, api::router(state))
        .with_graceful_shutdown(async move {
            shutdown_signal().await;
            tracing::info!("shutting down");
            // Long-lived streams would otherwise keep the server alive.
            hub.close_all();
        })
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
