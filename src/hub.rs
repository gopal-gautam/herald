//! In-memory fan-out of events to every open stream of a user.

use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
};

use serde::Deserialize;
use tokio::sync::broadcast;

use crate::models::Message;

const CHANNEL_CAPACITY: usize = 256;

#[derive(Debug, Clone)]
pub enum HubEvent {
    /// A new message. `json` is serialized once and shared by all subscribers.
    Message { msg: Arc<Message>, json: Arc<str> },
    /// The client with this id was deleted; streams authenticated with it must close.
    ClientRevoked(i64),
    /// The user was deleted; all of their streams must close.
    UserDeleted,
}

impl HubEvent {
    pub fn message(msg: Message) -> Self {
        let json: Arc<str> = serde_json::to_string(&msg).expect("message serializes").into();
        Self::Message { msg: Arc::new(msg), json }
    }
}

/// Per-stream filter, supplied as query parameters.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct StreamFilter {
    /// Only deliver messages of this application.
    pub appid: Option<i64>,
    /// Only deliver messages with at least this priority.
    pub min_priority: Option<i64>,
    /// Replay stored messages with an id greater than this before streaming live ones.
    pub after: Option<i64>,
}

impl StreamFilter {
    pub fn matches(&self, msg: &Message) -> bool {
        self.appid.is_none_or(|id| id == msg.app_id) && self.min_priority.is_none_or(|p| msg.priority >= p)
    }
}

#[derive(Default)]
pub struct Hub {
    channels: RwLock<HashMap<i64, broadcast::Sender<HubEvent>>>,
}

impl Hub {
    pub fn subscribe(&self, user_id: i64) -> broadcast::Receiver<HubEvent> {
        let mut channels = self.channels.write().expect("hub lock poisoned");
        channels.entry(user_id).or_insert_with(|| broadcast::channel(CHANNEL_CAPACITY).0).subscribe()
    }

    /// Delivers an event to every stream of `user_id`. Returns the number of receivers reached.
    pub fn publish(&self, user_id: i64, event: HubEvent) -> usize {
        let delivered = {
            let channels = self.channels.read().expect("hub lock poisoned");
            match channels.get(&user_id) {
                Some(tx) => tx.send(event).ok(),
                None => return 0,
            }
        };
        match delivered {
            Some(n) => n,
            None => {
                // Nobody is listening anymore: drop the channel to keep memory bounded.
                let mut channels = self.channels.write().expect("hub lock poisoned");
                if channels.get(&user_id).is_some_and(|tx| tx.receiver_count() == 0) {
                    channels.remove(&user_id);
                }
                0
            }
        }
    }

    pub fn connected_users(&self) -> usize {
        self.channels.read().expect("hub lock poisoned").len()
    }

    /// Drops every channel, which ends all open streams (used for graceful shutdown).
    pub fn close_all(&self) {
        self.channels.write().expect("hub lock poisoned").clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn msg(app_id: i64, priority: i64) -> Message {
        Message { id: 1, app_id, title: "t".into(), message: "m".into(), priority, extras: None, date: Utc::now() }
    }

    #[test]
    fn filter_matches() {
        let f = StreamFilter { appid: Some(2), min_priority: Some(5), after: None };
        assert!(f.matches(&msg(2, 5)));
        assert!(!f.matches(&msg(2, 4)));
        assert!(!f.matches(&msg(3, 9)));
        assert!(StreamFilter::default().matches(&msg(9, 0)));
    }

    #[tokio::test]
    async fn publish_reaches_only_the_user() {
        let hub = Hub::default();
        let mut rx1 = hub.subscribe(1);
        let _rx2 = hub.subscribe(2);
        assert_eq!(hub.publish(1, HubEvent::message(msg(1, 1))), 1);
        assert!(matches!(rx1.recv().await.unwrap(), HubEvent::Message { .. }));
        assert_eq!(hub.publish(3, HubEvent::UserDeleted), 0);
    }

    #[test]
    fn abandoned_channels_are_removed() {
        let hub = Hub::default();
        drop(hub.subscribe(1));
        assert_eq!(hub.connected_users(), 1);
        hub.publish(1, HubEvent::UserDeleted);
        assert_eq!(hub.connected_users(), 0);
    }
}
