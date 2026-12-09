use crate::config_gen::CONTROLLER_PORT;
use futures_util::StreamExt;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::Duration,
};
use tauri::{async_runtime::JoinHandle, ipc::Channel};
use tokio::time::{sleep, timeout};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{
        client::IntoClientRequest, http::header::AUTHORIZATION, protocol::WebSocketConfig, Message,
    },
};

#[derive(Default)]
pub struct Monitor {
    streams: Mutex<HashMap<String, JoinHandle<()>>>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Feed {
    Traffic,
    Connections,
    Logs,
}

#[derive(Serialize)]
#[serde(tag = "kind", content = "data", rename_all = "camelCase")]
pub enum Event {
    Traffic(Traffic),
    Connections(Connections),
    Log(Log),
    ConnectionState { feed: Feed, online: bool },
}

#[derive(Deserialize, Serialize)]
pub struct Traffic {
    up: u64,
    down: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connections {
    connections: Option<Vec<Connection>>,
}

#[derive(Deserialize, Serialize)]
struct Connection {
    id: String,
    metadata: Metadata,
    upload: u64,
    download: u64,
    start: String,
    chains: Option<Vec<String>>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    host: String,
    #[serde(rename = "sourceIP")]
    source_ip: String,
    #[serde(rename = "destinationIP")]
    destination_ip: String,
    source_port: String,
    destination_port: String,
    network: String,
    #[serde(default)]
    process: String,
}

#[derive(Deserialize, Serialize)]
pub struct Log {
    #[serde(rename = "type")]
    level: String,
    payload: String,
    #[serde(skip_deserializing)]
    time: u64,
}

impl Monitor {
    pub fn start(&self, id: String, secret: String, events: Channel<Event>) -> Result<(), String> {
        let mut streams = self.streams.lock().map_err(|err| err.to_string())?;
        if let Some(old) = streams.remove(&id) {
            old.abort();
        }
        let task = tauri::async_runtime::spawn(async move {
            tokio::join!(
                run(Feed::Traffic, &secret, &events),
                run(Feed::Connections, &secret, &events),
                run(Feed::Logs, &secret, &events),
            );
        });
        streams.insert(id, task);
        Ok(())
    }

    pub fn stop(&self, id: &str) {
        if let Ok(mut streams) = self.streams.lock() {
            if let Some(task) = streams.remove(id) {
                task.abort();
            }
        }
    }

    pub fn stop_all(&self) {
        if let Ok(mut streams) = self.streams.lock() {
            for (_, task) in streams.drain() {
                task.abort();
            }
        }
    }
}

impl Feed {
    fn route(self) -> &'static str {
        match self {
            Self::Traffic => "/traffic",
            Self::Connections => "/connections",
            Self::Logs => "/logs?level=info",
        }
    }

    fn decode(self, text: &str, secret: &str) -> serde_json::Result<Event> {
        match self {
            Self::Traffic => serde_json::from_str(text).map(Event::Traffic),
            Self::Connections => serde_json::from_str(text).map(Event::Connections),
            Self::Logs => {
                let mut log: Log = serde_json::from_str(text)?;
                log.payload = redact(&log.payload, secret);
                log.time = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64;
                Ok(Event::Log(log))
            }
        }
    }
}

async fn run(feed: Feed, secret: &str, events: &Channel<Event>) {
    let mut request = format!("ws://127.0.0.1:{CONTROLLER_PORT}{}", feed.route())
        .into_client_request()
        .expect("fixed mihomo WebSocket endpoint");
    let mut auth = format!("Bearer {secret}")
        .parse::<tokio_tungstenite::tungstenite::http::HeaderValue>()
        .expect("generated controller token is ASCII");
    auth.set_sensitive(true);
    request.headers_mut().insert(AUTHORIZATION, auth);
    let config = WebSocketConfig::default()
        .max_message_size(Some(8 * 1024 * 1024))
        .max_frame_size(Some(8 * 1024 * 1024));
    let mut backoff = 1;
    loop {
        let connect = connect_async_with_config(request.clone(), Some(config), false);
        if let Ok(Ok((mut socket, _))) = timeout(Duration::from_secs(3), connect).await {
            backoff = 1;
            if events
                .send(Event::ConnectionState { feed, online: true })
                .is_err()
            {
                return;
            }
            loop {
                let message = if matches!(feed, Feed::Logs) {
                    socket.next().await
                } else {
                    timeout(Duration::from_secs(6), socket.next())
                        .await
                        .unwrap_or_default()
                };
                match message {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(event) = feed.decode(text.as_str(), secret) {
                            if events.send(event).is_err() {
                                return;
                            }
                        }
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => {}
                }
            }
        }
        if events
            .send(Event::ConnectionState {
                feed,
                online: false,
            })
            .is_err()
        {
            return;
        }
        sleep(Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(5);
    }
}

fn redact(payload: &str, secret: &str) -> String {
    static URLS: OnceLock<Regex> = OnceLock::new();
    let urls = URLS.get_or_init(|| {
        Regex::new(r#"(?i)\b[a-z][a-z0-9+.-]*://[^\s"'<>]+"#).expect("valid URL redaction pattern")
    });
    let payload = payload.replace(secret, "[令牌已隐藏]");
    urls.replace_all(&payload, "[链接已隐藏]")
        .chars()
        .take(2048)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nullable_connections_and_actual_mihomo_field_names() {
        assert!(matches!(
            Feed::Connections
                .decode(r#"{"connections":null}"#, "token")
                .unwrap(),
            Event::Connections(Connections { connections: None })
        ));
        let sample = r#"{"connections":[{"id":"a","metadata":{"host":"test","network":"tcp","sourceIP":"127.0.0.1","destinationIP":"","sourcePort":"50123","destinationPort":"443"},"upload":22,"download":18,"start":"2026-12-09T10:00:00Z","chains":["node","Agent-Select"]}]}"#;
        let Event::Connections(Connections {
            connections: Some(rows),
        }) = Feed::Connections.decode(sample, "token").unwrap()
        else {
            panic!("expected a connection snapshot");
        };
        assert_eq!(rows[0].metadata.destination_port, "443");
        assert_eq!(rows[0].upload, 22);
    }

    #[test]
    fn strips_urls_and_tokens_from_streamed_log_messages() {
        assert_eq!(
            redact("JMS https://example.invalid/sub?k=subscription-secret failed with controller-secret", "controller-secret"),
            "JMS [链接已隐藏] failed with [令牌已隐藏]",
        );
    }
}
