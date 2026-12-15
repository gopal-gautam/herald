//! Lightweight Prometheus-compatible metrics.

use std::{
    fmt::Write,
    sync::{
        atomic::{AtomicI64, AtomicU64, Ordering},
        Arc,
    },
    time::Instant,
};

pub struct Metrics {
    started: Instant,
    pub messages_published: AtomicU64,
    pub messages_delivered: AtomicU64,
    pub rate_limited: AtomicU64,
    pub ws_connections: AtomicI64,
    pub sse_connections: AtomicI64,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            messages_published: AtomicU64::new(0),
            messages_delivered: AtomicU64::new(0),
            rate_limited: AtomicU64::new(0),
            ws_connections: AtomicI64::new(0),
            sse_connections: AtomicI64::new(0),
        }
    }
}

#[derive(Clone, Copy)]
pub enum StreamKind {
    WebSocket,
    Sse,
}

impl Metrics {
    fn gauge(&self, kind: StreamKind) -> &AtomicI64 {
        match kind {
            StreamKind::WebSocket => &self.ws_connections,
            StreamKind::Sse => &self.sse_connections,
        }
    }

    pub fn render(&self, connected_users: usize) -> String {
        let mut out = String::new();
        let mut metric = |name: &str, kind: &str, help: &str, value: String| {
            let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} {kind}\n{name} {value}");
        };
        metric(
            "herald_uptime_seconds",
            "gauge",
            "Seconds since the server started.",
            self.started.elapsed().as_secs().to_string(),
        );
        metric(
            "herald_messages_published_total",
            "counter",
            "Messages accepted from applications.",
            self.messages_published.load(Ordering::Relaxed).to_string(),
        );
        metric(
            "herald_messages_delivered_total",
            "counter",
            "Message deliveries to live streams.",
            self.messages_delivered.load(Ordering::Relaxed).to_string(),
        );
        metric(
            "herald_rate_limited_total",
            "counter",
            "Publish requests rejected by the rate limiter.",
            self.rate_limited.load(Ordering::Relaxed).to_string(),
        );
        metric(
            "herald_websocket_connections",
            "gauge",
            "Open WebSocket streams.",
            self.ws_connections.load(Ordering::Relaxed).to_string(),
        );
        metric(
            "herald_sse_connections",
            "gauge",
            "Open Server-Sent Events streams.",
            self.sse_connections.load(Ordering::Relaxed).to_string(),
        );
        metric("herald_connected_users", "gauge", "Users with at least one open stream.", connected_users.to_string());
        out
    }
}

/// Increments a connection gauge for as long as it is alive.
pub struct ConnectionGuard {
    metrics: Arc<Metrics>,
    kind: StreamKind,
}

impl ConnectionGuard {
    pub fn new(metrics: Arc<Metrics>, kind: StreamKind) -> Self {
        metrics.gauge(kind).fetch_add(1, Ordering::Relaxed);
        Self { metrics, kind }
    }
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.metrics.gauge(self.kind).fetch_sub(1, Ordering::Relaxed);
    }
}
