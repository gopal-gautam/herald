//! End-to-end streaming tests against a real TCP listener.

use std::time::Duration;

use futures::StreamExt;
use herald::{api, AppState, Config};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message as WsMessage;

struct Server {
    base: String,
    http: reqwest::Client,
    app_token: String,
    client_token: String,
    client_id: i64,
}

async fn start() -> Server {
    let config = Config { admin_password: Some("adminpass".into()), ..Config::default() };
    let state = AppState::new(config).await.unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, api::router(state)).await.unwrap() });

    let http = reqwest::Client::new();
    let app: Value = http
        .post(format!("{base}/application"))
        .basic_auth("admin", Some("adminpass"))
        .json(&json!({ "name": "stream-test" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let client: Value = http
        .post(format!("{base}/client"))
        .basic_auth("admin", Some("adminpass"))
        .json(&json!({ "name": "listener" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    Server {
        base,
        http,
        app_token: app["token"].as_str().unwrap().into(),
        client_token: client["token"].as_str().unwrap().into(),
        client_id: client["id"].as_i64().unwrap(),
    }
}

impl Server {
    async fn send(&self, message: &str, priority: i64) -> i64 {
        let v: Value = self
            .http
            .post(format!("{}/message", self.base))
            .header("X-Herald-Key", &self.app_token)
            .json(&json!({ "message": message, "priority": priority }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        v["id"].as_i64().unwrap()
    }

    fn ws_url(&self, query: &str) -> String {
        format!("{}/stream?token={}{query}", self.base.replace("http://", "ws://"), self.client_token)
    }
}

async fn next_text<S>(ws: &mut S) -> Value
where
    S: futures::Stream<Item = Result<WsMessage, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(5), ws.next()).await.expect("timed out").unwrap().unwrap();
        if let WsMessage::Text(t) = msg {
            return serde_json::from_str(t.as_str()).unwrap();
        }
    }
}

#[tokio::test]
async fn websocket_receives_live_filtered_messages() {
    let srv = start().await;
    let (mut ws, _) = tokio_tungstenite::connect_async(srv.ws_url("&min_priority=5")).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;

    srv.send("low", 1).await;
    srv.send("high", 9).await;
    let v = next_text(&mut ws).await;
    assert_eq!(v["message"], "high", "low priority message is filtered out");
    ws.close(None).await.unwrap();
}

#[tokio::test]
async fn websocket_replays_missed_messages_without_duplicates() {
    let srv = start().await;
    let first = srv.send("one", 5).await;
    srv.send("two", 5).await;
    srv.send("three", 5).await;

    let (mut ws, _) = tokio_tungstenite::connect_async(srv.ws_url(&format!("&after={first}"))).await.unwrap();
    assert_eq!(next_text(&mut ws).await["message"], "two");
    assert_eq!(next_text(&mut ws).await["message"], "three");
    srv.send("four", 5).await;
    assert_eq!(next_text(&mut ws).await["message"], "four");
}

#[tokio::test]
async fn deleting_a_client_closes_its_stream() {
    let srv = start().await;
    let (mut ws, _) = tokio_tungstenite::connect_async(srv.ws_url("")).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let res = srv
        .http
        .delete(format!("{}/client/{}", srv.base, srv.client_id))
        .basic_auth("admin", Some("adminpass"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 204);
    let closed = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(msg)) = ws.next().await {
            if matches!(msg, WsMessage::Close(_)) {
                return true;
            }
        }
        true
    })
    .await
    .expect("stream should close");
    assert!(closed);
}

#[tokio::test]
async fn sse_streams_and_resumes_from_last_event_id() {
    let srv = start().await;
    let first = srv.send("before", 5).await;
    srv.send("missed", 5).await;

    let res = srv
        .http
        .get(format!("{}/stream/sse", srv.base))
        .header("X-Herald-Key", &srv.client_token)
        .header("Last-Event-ID", first.to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    assert!(res.headers()["content-type"].to_str().unwrap().starts_with("text/event-stream"));

    let mut body = res.bytes_stream();
    let mut buf = String::new();
    let mut seen = Vec::new();
    let mut sent_live = false;
    while seen.len() < 2 {
        let chunk =
            tokio::time::timeout(Duration::from_secs(5), body.next()).await.expect("timed out").unwrap().unwrap();
        buf.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(pos) = buf.find("\n\n") {
            let event: String = buf.drain(..pos + 2).collect();
            if let Some(data) = event.lines().find_map(|l| l.strip_prefix("data:")) {
                let v: Value = serde_json::from_str(data.trim()).unwrap();
                seen.push(v["message"].as_str().unwrap().to_owned());
            }
        }
        if seen.len() == 1 && !sent_live {
            sent_live = true;
            srv.send("live", 5).await;
        }
    }
    assert_eq!(seen, vec!["missed", "live"]);
}
