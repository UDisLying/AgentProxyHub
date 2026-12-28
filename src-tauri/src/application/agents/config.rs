use crate::adapters::windows::{
    discovery as agent_detect, targets::is_browser_executable, uwp as uwp_helper,
};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, io, path::Path};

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

pub fn read(dir: &Path) -> io::Result<Vec<AgentConfig>> {
    read_file(&crate::adapters::storage::paths::config(dir).join("agents.json"))
}

pub(crate) fn read_file(path: &Path) -> io::Result<Vec<AgentConfig>> {
    let items: Vec<AgentConfig> = serde_json::from_slice(&fs::read(path)?).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "无法读取 agents.json，请检查其格式。",
        )
    })?;
    let mut ids = HashSet::new();
    for item in &items {
        if !valid_id(&item.id)
            || !ids.insert(&item.id)
            || item.args.iter().any(|a| a.contains('\0'))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "agents.json 存在重复或无效的应用标识或参数。",
            ));
        }
    }
    Ok(items)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_'))
}

pub(crate) fn validate(mut agent: AgentConfig) -> io::Result<AgentConfig> {
    agent.name = agent.name.trim().to_owned();
    agent.exe_path = agent.exe_path.trim().to_owned();
    agent.uwp_package_name = agent.uwp_package_name.trim().to_owned();
    agent.uwp_aumid = agent.uwp_aumid.trim().to_owned();
    agent.proxy_children = true;

    if agent.name.is_empty() || !valid_id(&agent.id) {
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
        if agent.isolated_profile.is_none() && is_browser_executable(Path::new(&agent.exe_path)) {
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
    Ok(agent)
}

pub fn save(dir: &Path, agent: AgentConfig) -> io::Result<()> {
    let agent = validate(agent)?;
    let _change = crate::application::config::lock()?;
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

pub(crate) fn write(dir: &Path, agents: &[AgentConfig]) -> io::Result<()> {
    crate::adapters::storage::config::persist(
        &crate::adapters::storage::paths::config(dir).join("agents.json"),
        agents,
    )
}

pub(crate) fn defaults() -> Vec<AgentConfig> {
    let powershell = std::env::var_os("SystemRoot")
        .map(|root| Path::new(&root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .unwrap_or_default();
    let detected = agent_detect::detect_agents();
    let find_detected = |id: &str| detected.iter().find(|item| item.id == id);

    use aph_rules::agents::catalog::{templates, Behavior, Probe};
    let mut items: Vec<_> = templates()
        .into_iter()
        .map(|def| {
            let shell = def.behavior == Behavior::Shell;
            AgentConfig {
                id: def.id.into(),
                name: def.name.into(),
                exe_path: if shell {
                    powershell.to_string_lossy().into_owned()
                } else {
                    String::new()
                },
                args: if shell {
                    vec!["-NoExit".into()]
                } else {
                    vec![]
                },
                proxy_children: true,
                is_uwp: def.probe == Probe::Codex,
                uwp_package_name: String::new(),
                uwp_aumid: String::new(),
                isolated_profile: (def.behavior == Behavior::Browser).then_some(true),
            }
        })
        .collect();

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
    use super::super::AgentsManager;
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
        crate::application::bootstrap::prepare(dir.path()).unwrap();
        let mut all = read(dir.path()).unwrap();
        assert_eq!(all.len(), 6);
        assert!(all
            .iter()
            .any(|item| item.id == "google-chrome" && item.isolated_profile == Some(true)));
        let mut agent = all.remove(0);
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
