//! Real-time delivery over WebSocket and Server-Sent Events.
//!
//! Both transports support filtering (`appid`, `min_priority`) and resuming: pass `after=<id>`
//! (or the standard `Last-Event-ID` header for SSE) and missed messages are replayed from the
//! database before live delivery starts, without gaps or duplicates.

use std::{convert::Infallible, sync::atomic::Ordering, sync::Arc, time::Duration};

use axum::{
    extract::{
        ws::{Message as WsMessage, WebSocket, WebSocketUpgrade},
        Query, State,
    },
    http::HeaderMap,
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
};
use futures::{stream, StreamExt};
use tokio::sync::broadcast::{error::RecvError, Receiver};

use crate::{
    auth::Principal,
    error::Result,
    hub::{HubEvent, StreamFilter},
    metrics::{ConnectionGuard, StreamKind},
    AppState,
};

const MAX_REPLAY: i64 = 1000;
const PING_INTERVAL: Duration = Duration::from_secs(30);

/// Missed messages to send before going live, plus the highest id seen
/// (live events at or below it are duplicates and get skipped).
struct Replay {
    events: Vec<(i64, Arc<str>)>,
    last_id: i64,
}

async fn replay(state: &AppState, user_id: i64, filter: &StreamFilter) -> Result<Replay> {
    let Some(after) = filter.after else {
        return Ok(Replay { events: Vec::new(), last_id: 0 });
    };
    let messages = state.db.messages_after(user_id, after, MAX_REPLAY).await?;
    let last_id = messages.last().map_or(after, |m| m.id);
    let events = messages
        .into_iter()
        .filter(|m| filter.matches(m))
        .map(|m| (m.id, Arc::<str>::from(serde_json::to_string(&m).expect("message serializes"))))
        .collect();
    Ok(Replay { events, last_id })
}

/// What a stream should do with the next hub event.
enum Next {
    Deliver(i64, Arc<str>),
    Skip,
    Close,
}

fn decide(
    event: std::result::Result<HubEvent, RecvError>,
    filter: &StreamFilter,
    last_id: i64,
    client_id: Option<i64>,
) -> Next {
    match event {
        Ok(HubEvent::Message { msg, json }) if msg.id > last_id && filter.matches(&msg) => Next::Deliver(msg.id, json),
        Ok(HubEvent::Message { .. }) => Next::Skip,
        Ok(HubEvent::ClientRevoked(id)) if Some(id) == client_id => Next::Close,
        Ok(HubEvent::ClientRevoked(_)) => Next::Skip,
        Ok(HubEvent::UserDeleted) | Err(RecvError::Closed) => Next::Close,
        Err(RecvError::Lagged(n)) => {
            tracing::warn!(skipped = n, "slow stream consumer dropped messages");
            Next::Skip
        }
    }
}

pub async fn websocket(
    State(state): State<AppState>,
    p: Principal,
    Query(filter): Query<StreamFilter>,
    ws: WebSocketUpgrade,
) -> Result<Response> {
    let rx = state.hub.subscribe(p.user.id);
    let replay = replay(&state, p.user.id, &filter).await?;
    Ok(ws.on_upgrade(move |socket| run_websocket(socket, state, rx, replay, filter, p.client_id)))
}

async fn run_websocket(
    mut socket: WebSocket,
    state: AppState,
    mut rx: Receiver<HubEvent>,
    replay: Replay,
    filter: StreamFilter,
    client_id: Option<i64>,
) {
    let _guard = ConnectionGuard::new(state.metrics.clone(), StreamKind::WebSocket);
    for (_, json) in replay.events {
        if socket.send(WsMessage::Text(json.as_ref().into())).await.is_err() {
            return;
        }
    }
    let mut ping = tokio::time::interval(PING_INTERVAL);
    ping.tick().await;
    loop {
        tokio::select! {
            event = rx.recv() => match decide(event, &filter, replay.last_id, client_id) {
                Next::Deliver(_, json) => {
                    if socket.send(WsMessage::Text(json.as_ref().into())).await.is_err() {
                        break;
                    }
                    state.metrics.messages_delivered.fetch_add(1, Ordering::Relaxed);
                }
                Next::Skip => {}
                Next::Close => {
                    let _ = socket.send(WsMessage::Close(None)).await;
                    break;
                }
            },
            incoming = socket.recv() => match incoming {
                None | Some(Err(_)) | Some(Ok(WsMessage::Close(_))) => break,
                Some(Ok(_)) => {} // clients do not send anything meaningful; pongs are handled by axum
            },
            _ = ping.tick() => {
                if socket.send(WsMessage::Ping(Default::default())).await.is_err() {
                    break;
                }
            }
        }
    }
}

fn sse_event(id: i64, json: &str) -> Event {
    Event::default().id(id.to_string()).data(json)
}

pub async fn sse(
    State(state): State<AppState>,
    p: Principal,
    Query(mut filter): Query<StreamFilter>,
    headers: HeaderMap,
) -> Result<Response> {
    // Browsers' EventSource sends Last-Event-ID automatically when reconnecting.
    if let Some(id) = headers.get("last-event-id").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse().ok()) {
        filter.after = Some(id);
    }
    let rx = state.hub.subscribe(p.user.id);
    let Replay { events, last_id } = replay(&state, p.user.id, &filter).await?;
    let guard = ConnectionGuard::new(state.metrics.clone(), StreamKind::Sse);
    let metrics = state.metrics.clone();
    let client_id = p.client_id;

    let replayed = stream::iter(events.into_iter().map(|(id, json)| Ok::<_, Infallible>(sse_event(id, &json))));
    let live = stream::unfold((rx, guard), move |(mut rx, guard)| {
        let metrics = metrics.clone();
        async move {
            loop {
                match decide(rx.recv().await, &filter, last_id, client_id) {
                    Next::Deliver(id, json) => {
                        metrics.messages_delivered.fetch_add(1, Ordering::Relaxed);
                        return Some((Ok(sse_event(id, &json)), (rx, guard)));
                    }
                    Next::Skip => continue,
                    Next::Close => return None,
                }
            }
        }
    });
    Ok(Sse::new(replayed.chain(live)).keep_alive(KeepAlive::default()).into_response())
}
