use futures_util::StreamExt;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::Path,
    sync::{Arc, Mutex, OnceLock},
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

const MAX_TRACKED_CONN_IDS: usize = 4096;

#[derive(Default)]
pub struct Monitor {
    streams: Mutex<HashMap<String, JoinHandle<()>>>,
    tracker: Arc<Mutex<ProcessTrafficTracker>>,
}

#[derive(Default)]
struct ProcessTrafficTracker {
    active_by_path: HashMap<String, usize>,
    active_by_name: HashMap<String, usize>,
    total_by_path: HashMap<String, u64>,
    total_by_name: HashMap<String, u64>,
    seen_order: VecDeque<String>,
    seen_ids: HashSet<String>,
}

impl ProcessTrafficTracker {
    fn reset(&mut self) {
        self.active_by_path.clear();
        self.active_by_name.clear();
        self.total_by_path.clear();
        self.total_by_name.clear();
        self.seen_order.clear();
        self.seen_ids.clear();
    }

    fn record_snapshot(&mut self, connections: &[Connection]) {
        self.active_by_path.clear();
        self.active_by_name.clear();

        for conn in connections {
            let norm_path = normalize_key(&conn.metadata.process_path);
            let norm_name = extract_exe_name(&conn.metadata.process, &conn.metadata.process_path);

            if !norm_path.is_empty() {
                *self.active_by_path.entry(norm_path.clone()).or_insert(0) += 1;
            }
            if !norm_name.is_empty() {
                *self.active_by_name.entry(norm_name.clone()).or_insert(0) += 1;
            }

            if self.seen_ids.insert(conn.id.clone()) {
                self.seen_order.push_back(conn.id.clone());
                if self.seen_order.len() > MAX_TRACKED_CONN_IDS {
                    if let Some(evicted) = self.seen_order.pop_front() {
                        self.seen_ids.remove(&evicted);
                    }
                }
                if !norm_path.is_empty() {
                    *self.total_by_path.entry(norm_path).or_insert(0) += 1;
                }
                if !norm_name.is_empty() {
                    *self.total_by_name.entry(norm_name).or_insert(0) += 1;
                }
            }
        }
    }

    fn match_tree(&self, paths: &HashSet<String>, names: &HashSet<String>) -> (usize, u64) {
        let mut active = 0usize;
        let mut total = 0u64;
        let mut matched_by_path = false;

        for path in paths {
            let key = normalize_key(path);
            if let Some(&count) = self.active_by_path.get(&key) {
                active += count;
                matched_by_path = true;
            }
            if let Some(&count) = self.total_by_path.get(&key) {
                total += count;
                matched_by_path = true;
            }
        }

        if !matched_by_path {
            for name in names {
                let key = name.trim().to_ascii_lowercase();
                if let Some(&count) = self.active_by_name.get(&key) {
                    active += count;
                }
                if let Some(&count) = self.total_by_name.get(&key) {
                    total += count;
                }
            }
        }

        (active, total)
    }
}

fn normalize_key(raw: &str) -> String {
    raw.trim().replace('/', "\\").to_ascii_lowercase()
}

fn extract_exe_name(process: &str, process_path: &str) -> String {
    let candidate = if !process.trim().is_empty() {
        process.trim()
    } else {
        process_path.trim()
    };
    Path::new(candidate)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(candidate)
        .trim()
        .to_ascii_lowercase()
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

impl Monitor {
    pub fn start(
        &self,
        id: String,
        controller_port: u16,
        secret: String,
        events: Channel<Event>,
    ) -> Result<(), String> {
        let mut streams = self.streams.lock().map_err(|err| err.to_string())?;
        if let Some(old) = streams.remove(&id) {
            old.abort();
        }
        let tracker = self.tracker.clone();
        let task = tauri::async_runtime::spawn(async move {
            tokio::join!(
                run(Feed::Traffic, controller_port, &secret, &events, None),
                run(
                    Feed::Connections,
                    controller_port,
                    &secret,
                    &events,
                    Some(tracker)
                ),
                run(Feed::Logs, controller_port, &secret, &events, None),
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
        self.reset_tracker();
    }

    pub fn reset_tracker(&self) {
        if let Ok(mut tracker) = self.tracker.lock() {
            tracker.reset();
        }
    }

    pub fn match_process_tree(
        &self,
        image_paths: &HashSet<String>,
        exe_names: &HashSet<String>,
    ) -> (usize, u64) {
        self.tracker
            .lock()
            .map(|t| t.match_tree(image_paths, exe_names))
            .unwrap_or((0, 0))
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

async fn run(
    feed: Feed,
    controller_port: u16,
    secret: &str,
    events: &Channel<Event>,
    tracker: Option<Arc<Mutex<ProcessTrafficTracker>>>,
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
                            if let (Some(tracker), Event::Connections(snapshot)) =
                                (&tracker, &event)
                            {
                                if let Ok(mut guard) = tracker.lock() {
                                    guard.record_snapshot(
                                        snapshot.connections.as_deref().unwrap_or(&[]),
                                    );
                                }
                            }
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
        if let Some(tracker) = &tracker {
            if let Ok(mut guard) = tracker.lock() {
                guard.active_by_path.clear();
                guard.active_by_name.clear();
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
    fn reads_nullable_connections_and_tracks_process_hits() {
        assert!(matches!(
            Feed::Connections
                .decode(r#"{"connections":null}"#, "token")
                .unwrap(),
            Event::Connections(Connections { connections: None })
        ));
        let sample = r#"{"connections":[{"id":"a","metadata":{"host":"api.anthropic.com","network":"tcp","sourceIP":"127.0.0.1","destinationIP":"","sourcePort":"50123","destinationPort":"443","process":"Antigravity.exe","processPath":"C:\\App\\Antigravity.exe"},"upload":22,"download":18,"start":"2026-12-09T10:00:00Z","chains":["node","Agent-Select"]}]}"#;
        let Event::Connections(Connections {
            connections: Some(rows),
        }) = Feed::Connections.decode(sample, "token").unwrap()
        else {
            panic!("expected a connection snapshot");
        };
        assert_eq!(rows[0].metadata.destination_port, "443");
        assert_eq!(rows[0].metadata.process_path, r"C:\App\Antigravity.exe");

        let mut tracker = ProcessTrafficTracker::default();
        tracker.record_snapshot(&rows);
        let paths = HashSet::from([r"c:\app\antigravity.exe".to_owned()]);
        let names = HashSet::from(["antigravity.exe".to_owned()]);
        assert_eq!(tracker.match_tree(&paths, &names), (1, 1));
        tracker.record_snapshot(&[]);
        assert_eq!(tracker.match_tree(&paths, &names), (0, 1));
    }

    #[test]
    fn strips_urls_and_tokens_from_streamed_log_messages() {
        assert_eq!(
            redact("JMS https://example.invalid/sub?k=subscription-secret failed with controller-secret", "controller-secret"),
            "JMS [链接已隐藏] failed with [令牌已隐藏]",
        );
    }
}
