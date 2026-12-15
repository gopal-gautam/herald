//! `herald send` and `herald listen`: small HTTP clients for scripts and terminals.

use std::{
    io::{IsTerminal, Read},
    time::Duration,
};

use anyhow::{bail, Context};
use clap::Args;
use futures::StreamExt;
use serde_json::{json, Value};

use crate::{auth::TOKEN_HEADER, models::Message};

#[derive(Debug, Args)]
pub struct SendArgs {
    /// Base URL of the Herald server.
    #[arg(long, env = "HERALD_URL", default_value = "http://localhost:8080")]
    pub url: String,
    /// Application token (app_...).
    #[arg(long, short = 'k', env = "HERALD_APP_TOKEN", hide_env_values = true)]
    pub token: String,
    /// Message title (defaults to the application name).
    #[arg(long, short)]
    pub title: Option<String>,
    /// Priority from 0 to 10 (defaults to the application's default priority).
    #[arg(long, short, value_parser = clap::value_parser!(i64).range(0..=10))]
    pub priority: Option<i64>,
    /// Extra JSON object attached to the message, e.g. '{"url":"https://..."}'.
    #[arg(long, short)]
    pub extras: Option<String>,
    /// Message text. Read from stdin when omitted, so you can pipe output into it.
    pub message: Vec<String>,
}

#[derive(Debug, Args)]
pub struct ListenArgs {
    /// Base URL of the Herald server.
    #[arg(long, env = "HERALD_URL", default_value = "http://localhost:8080")]
    pub url: String,
    /// Client token (cli_...).
    #[arg(long, short = 'k', env = "HERALD_CLIENT_TOKEN", hide_env_values = true)]
    pub token: String,
    /// Only show messages of this application id.
    #[arg(long)]
    pub appid: Option<i64>,
    /// Only show messages with at least this priority.
    #[arg(long)]
    pub min_priority: Option<i64>,
    /// Print raw JSON lines instead of formatted text.
    #[arg(long)]
    pub json: bool,
}

fn http() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent(concat!("herald-cli/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .build()?)
}

pub async fn send(args: SendArgs) -> anyhow::Result<()> {
    let message = if args.message.is_empty() {
        if std::io::stdin().is_terminal() {
            bail!("no message given: pass it as an argument or pipe it via stdin");
        }
        let mut buf = String::new();
        std::io::stdin().read_to_string(&mut buf).context("reading stdin")?;
        buf.trim_end().to_owned()
    } else {
        args.message.join(" ")
    };
    if message.trim().is_empty() {
        bail!("message is empty");
    }
    let mut body = json!({ "message": message });
    if let Some(t) = args.title {
        body["title"] = json!(t);
    }
    if let Some(p) = args.priority {
        body["priority"] = json!(p);
    }
    if let Some(e) = args.extras {
        let extras: Value = serde_json::from_str(&e).context("--extras must be valid JSON")?;
        body["extras"] = extras;
    }
    let res = http()?
        .post(format!("{}/message", args.url.trim_end_matches('/')))
        .header(TOKEN_HEADER, &args.token)
        .timeout(Duration::from_secs(30))
        .json(&body)
        .send()
        .await
        .context("connecting to the server")?;
    let status = res.status();
    let text = res.text().await.unwrap_or_default();
    if !status.is_success() {
        bail!("server returned {status}: {text}");
    }
    let msg: Message = serde_json::from_str(&text).context("decoding response")?;
    eprintln!("sent message #{}", msg.id);
    Ok(())
}

fn print_message(msg: &str, as_json: bool) {
    if as_json {
        println!("{msg}");
        return;
    }
    match serde_json::from_str::<Message>(msg) {
        Ok(m) => println!(
            "[{}] (P{}) {}: {}",
            m.date.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S"),
            m.priority,
            m.title,
            m.message
        ),
        Err(_) => println!("{msg}"),
    }
}

/// Streams messages over SSE, reconnecting with exponential backoff and resuming
/// from the last received message so nothing is missed.
pub async fn listen(args: ListenArgs) -> anyhow::Result<()> {
    let client = http()?;
    let mut url = reqwest::Url::parse(&format!("{}/stream/sse", args.url.trim_end_matches('/')))?;
    {
        let mut q = url.query_pairs_mut();
        if let Some(a) = args.appid {
            q.append_pair("appid", &a.to_string());
        }
        if let Some(p) = args.min_priority {
            q.append_pair("min_priority", &p.to_string());
        }
    }
    let mut last_id: Option<String> = None;
    let mut backoff = Duration::from_secs(1);
    loop {
        let mut req = client.get(url.clone()).header(TOKEN_HEADER, &args.token);
        if let Some(id) = &last_id {
            req = req.header("Last-Event-ID", id);
        }
        match req.send().await {
            Ok(res) if res.status().is_success() => {
                eprintln!("connected to {}", args.url);
                backoff = Duration::from_secs(1);
                let mut bytes = res.bytes_stream();
                let mut buf = String::new();
                let (mut data, mut id) = (String::new(), None::<String>);
                while let Some(chunk) = bytes.next().await {
                    let Ok(chunk) = chunk else { break };
                    buf.push_str(&String::from_utf8_lossy(&chunk));
                    while let Some(pos) = buf.find('\n') {
                        let line = buf[..pos].trim_end_matches('\r').to_owned();
                        buf.drain(..=pos);
                        if line.is_empty() {
                            if !data.is_empty() {
                                print_message(&data, args.json);
                                if id.is_some() {
                                    last_id = id.take();
                                }
                            }
                            data.clear();
                        } else if let Some(v) = line.strip_prefix("data:") {
                            if !data.is_empty() {
                                data.push('\n');
                            }
                            data.push_str(v.strip_prefix(' ').unwrap_or(v));
                        } else if let Some(v) = line.strip_prefix("id:") {
                            id = Some(v.trim().to_owned());
                        }
                    }
                }
                eprintln!("connection lost, reconnecting...");
            }
            Ok(res) if res.status() == reqwest::StatusCode::UNAUTHORIZED => {
                bail!("unauthorized: {}", res.text().await.unwrap_or_default());
            }
            Ok(res) => eprintln!("server returned {}, retrying in {backoff:?}", res.status()),
            Err(e) => eprintln!("connection failed ({e}), retrying in {backoff:?}"),
        }
        tokio::select! {
            _ = tokio::time::sleep(backoff) => {}
            _ = tokio::signal::ctrl_c() => return Ok(()),
        }
        backoff = (backoff * 2).min(Duration::from_secs(60));
    }
}
