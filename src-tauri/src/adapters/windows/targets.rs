use crate::{
    adapters::windows::discovery as agent_detect,
    adapters::windows::uwp as uwp_helper,
    application::agents::{self, AgentConfig},
};
use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

pub(crate) struct ResolvedTarget {
    pub launch_spec: OsString,
    pub packaged_aumid: bool,
    pub launch_path: PathBuf,
    pub primary_identity: PathBuf,
    pub fallback_identities: Vec<PathBuf>,
}

impl ResolvedTarget {
    pub fn all_identities(&self) -> Vec<PathBuf> {
        let mut all = vec![self.primary_identity.clone()];
        for extra in &self.fallback_identities {
            if !all
                .iter()
                .any(|p| p.as_os_str().eq_ignore_ascii_case(extra.as_os_str()))
            {
                all.push(extra.clone());
            }
        }
        all
    }
}

pub(crate) fn resolve_launch_target(agent: &AgentConfig) -> io::Result<ResolvedTarget> {
    let resolved_uwp = if agent.is_uwp && !agent.uwp_package_name.is_empty() {
        uwp_helper::resolve_package(&agent.uwp_package_name)
    } else {
        None
    };

    let configured_path = Path::new(&agent.exe_path);
    let gemini_target = agent_detect::resolve_gemini_launcher(configured_path);
    let launch_path = if let Some(target) = gemini_target {
        target
    } else if !agent.exe_path.is_empty() && agents::executable(&agent.exe_path).is_ok() {
        configured_path.to_path_buf()
    } else if let Some(pkg) = &resolved_uwp {
        agents::executable(&pkg.launch_path)?.to_path_buf()
    } else {
        agents::executable(&agent.exe_path)?.to_path_buf()
    };

    let alias_info = uwp_helper::resolve_app_exec_alias(&launch_path);

    let primary_identity = if let Some(alias) = &alias_info {
        fs::canonicalize(&alias.executable_path)?
    } else if let Ok(canonical) = fs::canonicalize(&launch_path) {
        canonical
    } else if let Some(pkg) = &resolved_uwp {
        fs::canonicalize(&pkg.executable_path)?
    } else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "无法解析 Agent 的可执行文件路径。",
        ));
    };

    let mut fallback_identities = Vec::new();
    // Map Squirrel top-level launcher stub (e.g. AnthropicClaude\claude.exe) to app-x.y.z\claude.exe
    if let Some(squirrel_app) = agent_detect::resolve_squirrel_versioned_exe(&primary_identity) {
        if let Ok(canon) = fs::canonicalize(squirrel_app) {
            fallback_identities.push(canon);
        }
    }
    // Map wt.exe wrapper stub to the actual resident WindowsTerminal.exe process
    if primary_identity
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("wt.exe"))
    {
        for pkg in uwp_helper::list_installed_packages() {
            if pkg
                .package_family_name
                .to_ascii_lowercase()
                .starts_with("microsoft.windowsterminal_")
            {
                if let Ok(canon) = fs::canonicalize(&pkg.executable_path) {
                    fallback_identities.push(canon);
                }
            }
        }
    }

    let resolved_aumid = if agent.is_uwp || alias_info.is_some() {
        let candidate = if !agent.uwp_aumid.trim().is_empty() {
            Some(agent.uwp_aumid.trim().to_owned())
        } else if let Some(alias) = &alias_info {
            (!alias.aumid.is_empty()).then(|| alias.aumid.clone())
        } else if let Some(pkg) = &resolved_uwp {
            (!pkg.aumid.is_empty()).then(|| pkg.aumid.clone())
        } else {
            None
        };
        candidate.filter(|id| uwp_helper::validate_aumid(id).is_ok())
    } else {
        None
    };

    let (launch_spec, packaged_aumid) = if let Some(aumid) = resolved_aumid {
        (OsString::from(aumid), true)
    } else {
        (launch_path.as_os_str().to_owned(), false)
    };

    Ok(ResolvedTarget {
        launch_spec,
        packaged_aumid,
        launch_path,
        primary_identity,
        fallback_identities,
    })
}

pub(crate) fn file_name(path: &Path) -> &str {
    path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
}

pub fn is_browser_executable(path: &Path) -> bool {
    use aph_rules::agents::catalog::{behavior, Behavior};
    behavior(file_name(path)) == Behavior::Browser
}
