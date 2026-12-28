use crate::{
    adapters::windows::processes::{AgentProcess, Conflict, TakeoverTimeout},
    application::agents::AgentsManager,
};
use serde::Serialize;
use std::{
    collections::HashMap,
    io,
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchError {
    pub code: &'static str,
    pub message: String,
    pub conflict_id: Option<u64>,
}

impl From<io::Error> for LaunchError {
    fn from(e: io::Error) -> Self {
        Self {
            code: "launchFailed",
            message: e.to_string(),
            conflict_id: None,
        }
    }
}
impl std::fmt::Display for LaunchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

struct Pending {
    ticket: u64,
    conflict: Conflict,
    expires: Instant,
    force_allowed: bool,
}

#[derive(Default)]
pub struct Confirmations {
    pending: Mutex<HashMap<String, Pending>>,
    next: AtomicU64,
}

impl Confirmations {
    fn remember(
        &self,
        id: &str,
        conflict: Conflict,
        timeout: bool,
        message: String,
    ) -> LaunchError {
        let ticket = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let Ok(mut pending) = self.pending.lock() else {
            return io::Error::other("无法记录启动确认").into();
        };
        pending.retain(|_, p| p.expires > Instant::now());
        pending.insert(
            id.to_owned(),
            Pending {
                ticket,
                conflict,
                expires: Instant::now() + Duration::from_secs(300),
                force_allowed: timeout,
            },
        );
        LaunchError {
            code: if timeout {
                "takeoverTimeout"
            } else {
                "unmanagedConflict"
            },
            message,
            conflict_id: Some(ticket),
        }
    }

    pub fn launch(
        &self,
        manager: &AgentsManager,
        dir: &Path,
        id: &str,
        port: u16,
        takeover: Option<(u64, bool)>,
    ) -> Result<Arc<AgentProcess>, LaunchError> {
        let prior = {
            let mut pending = self
                .pending
                .lock()
                .map_err(|_| io::Error::other("无法读取启动确认"))?;
            if let Some((ticket, force)) = takeover {
                if !pending.get(id).is_some_and(|p| {
                    p.ticket == ticket && p.expires > Instant::now() && p.force_allowed == force
                }) {
                    return Err(io::Error::other("确认已失效，请重新启动应用。").into());
                }
            }
            pending.remove(id)
        };
        let result = if let (Some((_, force)), Some(p)) = (takeover, prior) {
            match manager.takeover_and_start(&p.conflict, dir, id, port, force) {
                Err(e) if !force && e.get_ref().is_some_and(|e| e.is::<TakeoverTimeout>()) => {
                    return Err(self.remember(id, p.conflict, true, e.to_string()))
                }
                other => other,
            }
        } else {
            manager.start(dir, id, port)
        };
        result.map_err(
            |err| match err.get_ref().and_then(|e| e.downcast_ref::<Conflict>()) {
                Some(conflict) => self.remember(id, conflict.clone(), false, err.to_string()),
                None => err.into(),
            },
        )
    }
}

/// Window and tray use this same ordering. Re-read the port inside the operation
/// and check the shutdown gate again after a potentially slow core startup.
pub struct Launcher<'a> {
    pub manager: &'a AgentsManager,
    pub confirmations: &'a Confirmations,
    pub core: &'a crate::application::core::CoreManager,
    pub lifecycle: &'a crate::application::lifecycle::Shutdown,
}

impl Launcher<'_> {
    pub fn run(
        &self,
        dir: &Path,
        id: String,
        takeover: Option<(u64, bool)>,
        core_changed: impl Fn() + Send + Sync + 'static,
        agent_changed: impl Fn(bool, super::AgentStatus) + Send + Sync + 'static,
    ) -> Result<super::AgentStatus, LaunchError> {
        let _change = crate::application::config::lock()?;
        self.lifecycle.ensure_running()?;
        let status = self.core.status()?;
        let port = if status.running {
            status.mixed_port
        } else {
            self.core.start(dir, core_changed)?.mixed_port
        };
        self.lifecycle.ensure_running()?;
        let target = self
            .confirmations
            .launch(self.manager, dir, &id, port, takeover)?;
        let changed = Arc::new(agent_changed);
        let exited = changed.clone();
        let watch = target.clone();
        let watch_id = id.clone();
        let mgr = self.manager.clone();
        let status = super::AgentStatus::from_process(id.clone(), &target);
        let watcher = std::thread::Builder::new()
            .name(format!("agent-{}", status.pid))
            .spawn(move || {
                watch.wait_for_exit();
                mgr.remove_if_same(&watch_id, &watch);
                exited(false, super::AgentStatus::from_process(watch_id, &watch));
            });
        if let Err(err) = watcher {
            self.manager.remove_if_same(&id, &target);
            let _ = target.stop_gracefully();
            return Err(err.into());
        }
        changed(true, status.clone());
        Ok(status)
    }
}
