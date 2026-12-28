use futures_util::StreamExt;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{sync::OnceLock, time::Duration};
use tokio::time::{sleep, timeout};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{
        client::IntoClientRequest, http::header::AUTHORIZATION, protocol::WebSocketConfig, Message,
    },
};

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
    pub connections: Option<Vec<Connection>>,
}

#[derive(Deserialize, Serialize)]
pub struct Connection {
    pub id: String,
    pub metadata: Metadata,
    pub upload: u64,
    pub download: u64,
    pub start: String,
    pub chains: Option<Vec<String>>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metadata {
    pub host: String,
    #[serde(rename = "sourceIP")]
    pub source_ip: String,
    #[serde(rename = "destinationIP")]
    pub destination_ip: String,
    pub source_port: String,
    pub destination_port: String,
    pub network: String,
    #[serde(default)]
    pub process: String,
    #[serde(default, rename = "processPath")]
    pub process_path: String,
}

#[derive(Deserialize, Serialize)]
pub struct Log {
    #[serde(rename = "type")]
    level: String,
    payload: String,
    #[serde(skip_deserializing)]
    time: u64,
}

impl Feed {
    fn route(self) -> &'static str {
        match self {
            Self::Traffic => "/traffic",
            Self::Connections => "/connections",
            Self::Logs => "/logs?level=info",
        }
    }

    pub(crate) fn decode(self, text: &str, secret: &str) -> serde_json::Result<Event> {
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

pub(crate) async fn run(
    feed: Feed,
    controller_port: u16,
    secret: &str,
    emit: &(impl Fn(Event) -> bool + Sync),
) {
    let mut request = format!("ws://127.0.0.1:{controller_port}{}", feed.route())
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
            if !emit(Event::ConnectionState { feed, online: true }) {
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
                            if !emit(event) {
                                return;
                            }
                        }
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => {}
                }
            }
        }
        if !emit(Event::ConnectionState {
            feed,
            online: false,
        }) {
            return;
        }
        sleep(Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(5);
    }
}

pub(crate) fn redact(payload: &str, secret: &str) -> String {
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
