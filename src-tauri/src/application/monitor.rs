pub use crate::adapters::mihomo::feeds::Event;
use crate::adapters::mihomo::feeds::{run, Connection, Feed};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::Path,
    sync::{Arc, Mutex},
};
use tokio::task::JoinHandle;

const MAX_TRACKED_CONN_IDS: usize = 4096;

#[derive(Default)]
pub struct Monitor {
    session: Mutex<Option<(String, JoinHandle<()>)>>,
    tracker: Arc<Mutex<ProcessTrafficTracker>>,
}

#[derive(Default)]
struct ProcessTrafficTracker {
    generation: u64,
    active_by_path: HashMap<String, usize>,
    active_by_name: HashMap<String, usize>,
    total_by_path: HashMap<String, u64>,
    total_by_name: HashMap<String, u64>,
    seen_order: VecDeque<String>,
    seen_ids: HashSet<String>,
}

impl ProcessTrafficTracker {
    fn accept(&mut self, generation: u64, event: &Event) -> bool {
        if self.generation != generation {
            return false;
        }
        match event {
            Event::Connections(snapshot) => {
                self.record_snapshot(snapshot.connections.as_deref().unwrap_or(&[]))
            }
            Event::ConnectionState {
                feed: Feed::Connections,
                online: false,
            } => self.record_snapshot(&[]),
            _ => {}
        }
        true
    }

    fn reset(&mut self) {
        self.generation = self.generation.wrapping_add(1);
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

impl Monitor {
    pub fn start(
        &self,
        id: String,
        controller_port: u16,
        secret: String,
        send: impl Fn(Event) -> bool + Send + Sync + 'static,
    ) -> Result<(), String> {
        let mut current = self.session.lock().map_err(|e| e.to_string())?;
        if let Some((_, old)) = current.take() {
            old.abort();
        }
        let tracker = self.tracker.clone();
        let generation = {
            let mut lock = tracker.lock().map_err(|e| e.to_string())?;
            lock.reset();
            lock.generation
        };
        let task = tokio::spawn(async move {
            let emit = |event: Event| {
                let accepted = tracker
                    .lock()
                    .is_ok_and(|mut state| state.accept(generation, &event));
                accepted && send(event)
            };
            tokio::join!(
                run(Feed::Traffic, controller_port, &secret, &emit),
                run(Feed::Connections, controller_port, &secret, &emit),
                run(Feed::Logs, controller_port, &secret, &emit)
            );
        });
        *current = Some((id, task));
        Ok(())
    }

    pub fn stop(&self, id: &str) {
        if let Ok(mut session) = self.session.lock() {
            if session.as_ref().is_some_and(|(active, _)| active == id) {
                if let Some((_, task)) = session.take() {
                    task.abort();
                }
                self.reset_tracker();
            }
        }
    }

    pub fn stop_all(&self) {
        if let Ok(mut session) = self.session.lock() {
            if let Some((_, task)) = session.take() {
                task.abort();
            }
            self.reset_tracker();
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::mihomo::feeds::{redact, Connections};
    #[test]
    fn tracker_ignores_retired_session_after_restart() {
        let mut state = ProcessTrafficTracker::default();
        let old = state.generation;
        state.reset();
        let event = Event::Connections(Connections { connections: None });
        assert!(!state.accept(old, &event));
        assert!(state.accept(state.generation, &event));
    }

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
