use super::{read, write};
use crate::{
    adapters::{
        proxylane::ProxyLaneHost,
        windows::processes::{close_unmanaged_instances, AgentProcess, Conflict},
    },
    application::monitor::Monitor,
};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    io,
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatus {
    pub id: String,
    pub pid: u32,
    pub instance_id: u64,
    pub launch_port: u16,
    pub launch_mode: &'static str,
    pub proxy_override: bool,
    pub active_connections: usize,
    pub total_connections: u64,
}

impl AgentStatus {
    pub fn from_process(id: String, target: &AgentProcess) -> Self {
        use aph_rules::agents::launch::LaunchMode;
        let info = target.launch;
        Self {
            id,
            pid: target.pid(),
            instance_id: info.instance_id,
            launch_port: info.launch_port,
            launch_mode: match info.mode {
                LaunchMode::Browser => "browser",
                LaunchMode::Packaged => "packaged",
                LaunchMode::ProxyLane => "proxyLane",
            },
            proxy_override: info.proxy_override,
            active_connections: 0,
            total_connections: 0,
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningAgentSummary {
    pub id: String,
    pub name: String,
    pub pid: u32,
}

#[derive(Clone, Default)]
pub struct AgentsManager {
    running: Arc<Mutex<HashMap<String, Arc<AgentProcess>>>>,
    launching: Arc<Mutex<HashSet<String>>>,
    host: Arc<Mutex<ProxyLaneHost>>,
}

struct LaunchingGuard<'a> {
    launching: &'a Mutex<HashSet<String>>,
    id: String,
}

impl Drop for LaunchingGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut set) = self.launching.lock() {
            set.remove(&self.id);
        }
    }
}

impl AgentsManager {
    /// Non-blocking snapshot of running managed agents and their live proxy hit statistics.
    pub fn statuses(&self, monitor: Option<&Monitor>) -> Vec<AgentStatus> {
        let entries: Vec<(String, Arc<AgentProcess>)> = self
            .running
            .lock()
            .map(|map| map.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();

        let mut statuses = Vec::new();
        let mut stale_ids = Vec::new();

        for (id, target) in entries {
            if target.is_running() {
                let (active_connections, total_connections) = if let Some(mon) = monitor {
                    let (paths, names) = target.tree_signatures();
                    mon.match_process_tree(&paths, &names)
                } else {
                    (0, 0)
                };
                statuses.push(AgentStatus {
                    active_connections,
                    total_connections,
                    ..AgentStatus::from_process(id, &target)
                });
            } else {
                stale_ids.push((id, target));
            }
        }

        if !stale_ids.is_empty() {
            if let Ok(mut map) = self.running.lock() {
                for (id, stale_target) in stale_ids {
                    if map
                        .get(&id)
                        .is_some_and(|cur| Arc::ptr_eq(cur, &stale_target))
                    {
                        map.remove(&id);
                    }
                }
            }
        }

        statuses
    }

    pub fn is_agent_running(&self, id: &str) -> bool {
        let proc_opt = self
            .running
            .lock()
            .ok()
            .and_then(|map| map.get(id).cloned());
        proc_opt.is_some_and(|p| p.is_running())
    }

    pub fn running_summaries(&self, dir: &Path) -> Vec<RunningAgentSummary> {
        let configs = read(dir).unwrap_or_default();
        let entries: Vec<(String, Arc<AgentProcess>)> = self
            .running
            .lock()
            .map(|map| map.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();

        entries
            .into_iter()
            .filter(|(_, proc_ref)| proc_ref.is_running())
            .map(|(id, proc_ref)| {
                let name = configs
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| id.clone());
                RunningAgentSummary {
                    id,
                    name,
                    pid: proc_ref.pid(),
                }
            })
            .collect()
    }

    pub fn managed_pids(&self) -> HashSet<u32> {
        let entries: Vec<Arc<AgentProcess>> = self
            .running
            .lock()
            .map(|map| map.values().cloned().collect())
            .unwrap_or_default();
        entries
            .into_iter()
            .filter(|p| p.is_running())
            .map(|p| p.pid())
            .collect()
    }

    pub fn start(&self, dir: &Path, id: &str, mixed_port: u16) -> io::Result<Arc<AgentProcess>> {
        if self.is_agent_running(id) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "该 Agent 已在受控运行中。",
            ));
        }

        {
            let mut set = self
                .launching
                .lock()
                .map_err(|err| io::Error::other(err.to_string()))?;
            if !set.insert(id.to_owned()) {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "该 Agent 正在启动中，请稍候。",
                ));
            }
        }
        let _guard = LaunchingGuard {
            launching: &self.launching,
            id: id.to_owned(),
        };

        let config = read(dir)?
            .into_iter()
            .find(|agent| agent.id == id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到该 Agent。"))?;

        let target = {
            let mut host = self
                .host
                .lock()
                .map_err(|err| io::Error::other(err.to_string()))?;
            Arc::new(host.launch_agent(dir, &config, mixed_port)?)
        };

        if let Ok(mut map) = self.running.lock() {
            map.insert(id.to_owned(), target.clone());
        }
        Ok(target)
    }

    pub fn takeover_and_start(
        &self,
        expected: &Conflict,
        dir: &Path,
        id: &str,
        mixed_port: u16,
        force: bool,
    ) -> io::Result<Arc<AgentProcess>> {
        let config = read(dir)?
            .into_iter()
            .find(|agent| agent.id == id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到该 Agent。"))?;
        if self.is_agent_running(id) {
            return Err(io::Error::other("该应用已启动，请重新检查。"));
        }
        let managed = self.managed_pids();
        close_unmanaged_instances(expected, &config, &managed, force)?;
        self.start(dir, id, mixed_port)
    }

    pub fn remove_if_same(&self, id: &str, expected: &Arc<AgentProcess>) {
        if let Ok(mut map) = self.running.lock() {
            if map.get(id).is_some_and(|cur| Arc::ptr_eq(cur, expected)) {
                map.remove(id);
            }
        }
    }

    pub fn stop_instance(&self, pid: u32, instance_id: u64) -> io::Result<()> {
        let process = self
            .running
            .lock()
            .map_err(|err| io::Error::other(err.to_string()))?
            .values()
            .find(|target| {
                target.launch.instance_id == instance_id
                    && target.is_running()
                    && target.pid() == pid
            })
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到正在托管的 Agent。"))?;
        process.stop_gracefully()
    }

    pub fn stop_all_agents_gracefully(&self) -> io::Result<()> {
        // Keep ownership until the exit watcher observes the actual exit.
        let targets: Vec<_> = self
            .running
            .lock()
            .map_err(|err| io::Error::other(err.to_string()))?
            .values()
            .cloned()
            .collect();
        let mut result = Ok(());
        for target in targets {
            if let Err(error) = target.stop_gracefully() {
                result = Err(error);
            }
        }
        result
    }

    pub fn host_port(&self) -> io::Result<Option<u16>> {
        self.host
            .lock()
            .map_err(|e| io::Error::other(e.to_string()))?
            .running_port()
    }

    pub fn reconfigure_port(&self, dir: &Path, mixed_port: u16) -> io::Result<()> {
        let mut host = self
            .host
            .lock()
            .map_err(|err| io::Error::other(err.to_string()))?;
        host.reconfigure_port(dir, mixed_port)
    }

    pub fn stop_host(&self) -> io::Result<()> {
        self.host
            .lock()
            .map_err(|err| io::Error::other(err.to_string()))?
            .stop()
    }

    pub fn remove(&self, dir: &Path, id: &str) -> io::Result<()> {
        let _change = crate::application::config::lock()?;
        if self.is_agent_running(id) {
            return Err(io::Error::other("请停止该 Agent 后再删除。"));
        }
        let mut configs = read(dir)?;
        configs.retain(|config| config.id != id);
        write(dir, &configs)
    }
}
