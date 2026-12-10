use crate::{
    agent_detect,
    proxylane::{AgentProcess, ProxyLaneHost},
    uwp_helper,
};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, io, path::Path, sync::Arc};

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentConfig {
    pub id: String,
    pub name: String,
    pub exe_path: String,
    pub args: Vec<String>,
    pub proxy_children: bool,
    pub is_uwp: bool,
    pub uwp_package_name: String,
}

#[derive(Clone, Serialize)]
pub struct AgentStatus {
    pub id: String,
    pub pid: u32,
}

#[derive(Default)]
pub struct Agents {
    pub running: HashMap<String, Arc<AgentProcess>>,
    host: ProxyLaneHost,
}

impl Agents {
    pub fn statuses(&self) -> Vec<AgentStatus> {
        self.running
            .iter()
            .filter(|(_, target)| target.is_running())
            .map(|(id, target)| AgentStatus {
                id: id.clone(),
                pid: target.pid(),
            })
            .collect()
    }

    pub fn start(&mut self, dir: &Path, id: &str) -> io::Result<Arc<AgentProcess>> {
        if self
            .running
            .get(id)
            .is_some_and(|target| target.is_running())
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "该 Agent 已在运行。",
            ));
        }
        let config = read(dir)?
            .into_iter()
            .find(|agent| agent.id == id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到该 Agent。"))?;
        let target = Arc::new(self.host.launch_agent(dir, &config)?);
        self.running.insert(id.to_owned(), target.clone());
        Ok(target)
    }

    pub fn stop_host(&mut self) {
        self.host.stop();
    }

    pub fn remove(&self, dir: &Path, id: &str) -> io::Result<()> {
        if self
            .running
            .get(id)
            .is_some_and(|target| target.is_running())
        {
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
        }
    }
    if agent.args.iter().any(|arg| arg.contains('\0')) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "启动参数包含空字符。",
        ));
    }
    if agent.is_uwp && !agent.uwp_package_name.is_empty() {
        uwp_helper::validate_package(&agent.uwp_package_name)?;
        if agent.exe_path.is_empty() {
            if let Some(pkg) = uwp_helper::resolve_package(&agent.uwp_package_name) {
                agent.exe_path = pkg.launch_path;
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
        ("antigravity", "Antigravity IDE", "", false, vec![]),
        ("claude-desktop", "Claude Desktop", "", false, vec![]),
        ("codex-desktop", "Codex Desktop", "", true, vec![]),
        ("gemini-desktop", "Gemini", "", false, vec![]),
        ("google-chrome", "Google Chrome", "", false, vec![]),
        (
            "powershell-agent",
            "AI CLI 终端 (PowerShell)",
            powershell.to_str().unwrap_or_default(),
            false,
            vec!["-NoExit".into()],
        ),
    ]
    .into_iter()
    .map(|(id, name, exe_path, is_uwp, args)| AgentConfig {
        id: id.into(),
        name: name.into(),
        exe_path: exe_path.into(),
        args,
        proxy_children: true,
        is_uwp,
        uwp_package_name: String::new(),
    })
    .collect::<Vec<_>>();

    for item in &mut items {
        if item.exe_path.is_empty() {
            if let Some(found) = find_detected(&item.id) {
                item.exe_path = found.exe_path.clone();
                item.is_uwp = found.is_uwp;
                item.uwp_package_name = found.uwp_package_name.clone();
            }
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_edits_and_keeps_removed_templates_removed() {
        let dir = tempfile::tempdir().unwrap();
        let mut agent = read(dir.path()).unwrap().remove(0);
        agent.name = "我的 Agent".into();
        agent.args = vec!["with spaces".into(), String::new()];
        agent.proxy_children = false;
        save(dir.path(), agent.clone()).unwrap();
        let stored = read(dir.path()).unwrap().remove(0);
        assert_eq!(stored.name, agent.name);
        assert_eq!(stored.args, agent.args);
        assert!(!stored.proxy_children);
        Agents::default().remove(dir.path(), &agent.id).unwrap();
        assert_eq!(read(dir.path()).unwrap().len(), 5);
    }
}
