use crate::{
    agent_detect,
    monitor::Monitor,
    proxylane::{self, AgentProcess, ProxyLaneHost},
    uwp_helper,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::Path,
    sync::{Arc, Mutex},
};

fn default_true() -> bool {
    true
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentConfig {
    pub id: String,
    pub name: String,
    pub exe_path: String,
    pub args: Vec<String>,
    #[serde(default = "default_true")]
    pub proxy_children: bool,
    pub is_uwp: bool,
    pub uwp_package_name: String,
    #[serde(default)]
    pub uwp_aumid: String,
    #[serde(default)]
    pub isolated_profile: Option<bool>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatus {
    pub id: String,
    pub pid: u32,
    pub active_connections: usize,
    pub total_connections: u64,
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
                    id,
                    pid: target.pid(),
                    active_connections,
                    total_connections,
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

    pub fn start(
        &self,
        dir: &Path,
        id: &str,
        mixed_port: u16,
    ) -> io::Result<Arc<AgentProcess>> {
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
        dir: &Path,
        id: &str,
        mixed_port: u16,
        force: bool,
    ) -> io::Result<Arc<AgentProcess>> {
        let config = read(dir)?
            .into_iter()
            .find(|agent| agent.id == id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到该 Agent。"))?;
        let managed = self.managed_pids();
        proxylane::close_unmanaged_instances(&config, &managed, force)?;
        self.start(dir, id, mixed_port)
    }

    pub fn remove_if_same(&self, id: &str, expected: &Arc<AgentProcess>) {
        if let Ok(mut map) = self.running.lock() {
            if map.get(id).is_some_and(|cur| Arc::ptr_eq(cur, expected)) {
                map.remove(id);
            }
        }
    }

    pub fn stop_by_pid(&self, pid: u32) -> io::Result<()> {
        let process = self
            .running
            .lock()
            .map_err(|err| io::Error::other(err.to_string()))?
            .values()
            .find(|target| target.pid() == pid && target.is_running())
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到正在托管的 Agent。"))?;
        process.stop_gracefully()
    }

    pub fn stop_all_agents_gracefully(&self) {
        let targets: Vec<Arc<AgentProcess>> = self
            .running
            .lock()
            .map(|mut map| map.drain().map(|(_, v)| v).collect())
            .unwrap_or_default();
        for target in targets {
            let _ = target.stop_gracefully();
        }
    }

    pub fn reconfigure_port(&self, dir: &Path, mixed_port: u16) -> io::Result<()> {
        let mut host = self
            .host
            .lock()
            .map_err(|err| io::Error::other(err.to_string()))?;
        host.reconfigure_port(dir, mixed_port)
    }

    pub fn stop_host(&self) {
        if let Ok(mut host) = self.host.lock() {
            host.stop();
        }
    }

    pub fn remove(&self, dir: &Path, id: &str) -> io::Result<()> {
        if self.is_agent_running(id) {
            return Err(io::Error::other("请停止该 Agent 后再删除。"));
        }
        let mut configs = read(dir)?;
        configs.retain(|config| config.id != id);
        write(dir, &configs)
    }
}

pub fn read(dir: &Path) -> io::Result<Vec<AgentConfig>> {
    let path = dir.join("agents.json");
    match fs::read(&path) {
        Ok(json) => serde_json::from_slice(&json).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "无法读取 agents.json，请检查其格式。",
            )
        }),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            let configs = defaults();
            write(dir, &configs)?;
            Ok(configs)
        }
        Err(err) => Err(err),
    }
}

pub fn save(dir: &Path, mut agent: AgentConfig) -> io::Result<()> {
    agent.name = agent.name.trim().to_owned();
    agent.exe_path = agent.exe_path.trim().to_owned();
    agent.uwp_package_name = agent.uwp_package_name.trim().to_owned();
    agent.uwp_aumid = agent.uwp_aumid.trim().to_owned();
    agent.proxy_children = true;

    if agent.name.is_empty()
        || agent.id.is_empty()
        || !agent
            .id
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_'))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Agent 名称和标识必须有效。",
        ));
    }
    if !agent.exe_path.is_empty() {
        executable(&agent.exe_path)?;
        if let Some(alias) = uwp_helper::resolve_app_exec_alias(Path::new(&agent.exe_path)) {
            agent.is_uwp = true;
            if agent.uwp_package_name.is_empty() {
                agent.uwp_package_name = alias.package_family_name;
            }
            if agent.uwp_aumid.is_empty() && !alias.aumid.is_empty() {
                agent.uwp_aumid = alias.aumid;
            }
        }
        if agent.isolated_profile.is_none()
            && proxylane::is_browser_executable(Path::new(&agent.exe_path))
        {
            agent.isolated_profile = Some(false);
        }
    }
    if agent.args.iter().any(|arg| arg.contains('\0')) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "启动参数包含空字符。",
        ));
    }
    if !agent.uwp_aumid.is_empty() {
        uwp_helper::validate_aumid(&agent.uwp_aumid)?;
    }
    if agent.is_uwp && !agent.uwp_package_name.is_empty() {
        uwp_helper::validate_package(&agent.uwp_package_name)?;
        if let Some(pkg) = uwp_helper::resolve_package(&agent.uwp_package_name) {
            if agent.exe_path.is_empty() {
                agent.exe_path = pkg.launch_path;
            }
            if agent.uwp_aumid.is_empty() && !pkg.aumid.is_empty() {
                agent.uwp_aumid = pkg.aumid;
            }
        }
    }
    let mut configs = read(dir)?;
    if let Some(existing) = configs.iter_mut().find(|existing| existing.id == agent.id) {
        *existing = agent;
    } else {
        configs.push(agent);
    }
    write(dir, &configs)
}

pub fn executable(value: &str) -> io::Result<&Path> {
    let path = Path::new(value);
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        || (!path.is_file() && !uwp_helper::is_app_exec_alias(path))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "请选择有效的 .exe 可执行文件或 UWP 应用别名。",
        ));
    }
    Ok(path)
}

fn write(dir: &Path, agents: &[AgentConfig]) -> io::Result<()> {
    use std::io::Write;
    fs::create_dir_all(dir)?;
    let mut temporary = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(temporary.as_file_mut(), agents)?;
    temporary.write_all(b"\n")?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(dir.join("agents.json"))
        .map_err(|err| err.error)?;
    Ok(())
}

fn defaults() -> Vec<AgentConfig> {
    let powershell = std::env::var_os("SystemRoot")
        .map(|root| Path::new(&root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .unwrap_or_default();
    let detected = agent_detect::detect_agents();
    let find_detected = |id: &str| detected.iter().find(|item| item.id == id);

    let mut items = vec![
        ("antigravity", "Antigravity IDE", "", false, None, vec![]),
        ("claude-desktop", "Claude Desktop", "", false, None, vec![]),
        ("codex-desktop", "Codex Desktop", "", true, None, vec![]),
        ("gemini-desktop", "Gemini", "", false, None, vec![]),
        (
            "google-chrome",
            "Google Chrome",
            "",
            false,
            Some(true),
            vec![],
        ),
        (
            "powershell-agent",
            "AI CLI 终端 (PowerShell)",
            powershell.to_str().unwrap_or_default(),
            false,
            None,
            vec!["-NoExit".into()],
        ),
    ]
    .into_iter()
    .map(
        |(id, name, exe_path, is_uwp, isolated_profile, args)| AgentConfig {
            id: id.into(),
            name: name.into(),
            exe_path: exe_path.into(),
            args,
            proxy_children: true,
            is_uwp,
            uwp_package_name: String::new(),
            uwp_aumid: String::new(),
            isolated_profile,
        },
    )
    .collect::<Vec<_>>();

    for item in &mut items {
        if item.exe_path.is_empty() {
            if let Some(found) = find_detected(&item.id) {
                item.exe_path = found.exe_path.clone();
                item.is_uwp = found.is_uwp;
                item.uwp_package_name = found.uwp_package_name.clone();
                item.uwp_aumid = found.uwp_aumid.clone();
                if item.isolated_profile.is_none() {
                    item.isolated_profile = found.isolated_profile;
                }
            }
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserializes_legacy_agents_json_without_new_optional_fields() {
        let legacy = r#"[{
            "id": "google-chrome",
            "name": "Google Chrome",
            "exePath": "",
            "args": [],
            "proxyChildren": false,
            "isUwp": false,
            "uwpPackageName": ""
        }]"#;
        let parsed: Vec<AgentConfig> = serde_json::from_str(legacy).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].uwp_aumid, "");
        assert_eq!(parsed[0].isolated_profile, None);
    }

    #[test]
    fn stores_edits_and_keeps_removed_templates_removed() {
        let dir = tempfile::tempdir().unwrap();
        let mut agent = read(dir.path()).unwrap().remove(0);
        agent.name = "我的 Agent".into();
        agent.args = vec!["with spaces".into(), String::new()];
        save(dir.path(), agent.clone()).unwrap();
        let stored = read(dir.path()).unwrap().remove(0);
        assert_eq!(stored.name, agent.name);
        assert_eq!(stored.args, agent.args);
        assert!(stored.proxy_children);
        AgentsManager::default()
            .remove(dir.path(), &agent.id)
            .unwrap();
        assert_eq!(read(dir.path()).unwrap().len(), 5);
    }
}
