use crate::uwp_helper::{self, InstalledUwpApp};
use serde::Serialize;
use std::{
    env, fs,
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS},
    System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ,
    },
};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedAgent {
    pub id: String,
    pub name: String,
    pub exe_path: String,
    pub args: Vec<String>,
    pub proxy_children: bool,
    pub is_uwp: bool,
    pub uwp_package_name: String,
    pub uwp_aumid: String,
    pub isolated_profile: Option<bool>,
    pub source: String,
}

struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
}

pub fn detect_agents() -> Vec<DetectedAgent> {
    let uwp_apps = uwp_helper::list_installed_packages();
    let mut detected = Vec::new();

    if let Some(agent) = detect_codex_desktop(&uwp_apps) {
        detected.push(agent);
    }
    if let Some(agent) = detect_antigravity() {
        detected.push(agent);
    }
    if let Some(agent) = detect_claude_desktop(&uwp_apps) {
        detected.push(agent);
    }
    if let Some(agent) = detect_claude_code() {
        detected.push(agent);
    }
    if let Some(agent) = detect_codex_cli() {
        detected.push(agent);
    }
    if let Some(agent) = detect_cursor() {
        detected.push(agent);
    }
    if let Some(agent) = detect_windsurf() {
        detected.push(agent);
    }
    if let Some(agent) = detect_trae() {
        detected.push(agent);
    }
    if let Some(agent) = detect_kiro() {
        detected.push(agent);
    }
    if let Some(agent) = detect_chatgpt_desktop(&uwp_apps) {
        detected.push(agent);
    }
    if let Some(agent) = detect_gemini_desktop() {
        detected.push(agent);
    }
    if let Some(agent) = detect_chrome() {
        detected.push(agent);
    }

    detected
}

fn detect_codex_desktop(uwp_apps: &[InstalledUwpApp]) -> Option<DetectedAgent> {
    let app = find_uwp_by_prefix(uwp_apps, "OpenAI.Codex_")?;
    Some(DetectedAgent {
        id: "codex-desktop".into(),
        name: "Codex Desktop".into(),
        exe_path: app.launch_path.clone(),
        args: Vec::new(),
        proxy_children: true,
        is_uwp: true,
        uwp_package_name: app.package_family_name.clone(),
        uwp_aumid: app.aumid.clone(),
        isolated_profile: None,
        source: "Microsoft Store (UWP)".into(),
    })
}

fn detect_antigravity() -> Option<DetectedAgent> {
    let mut candidates = Vec::new();
    if let Some(local) = env_path("LOCALAPPDATA") {
        candidates.push(local.join(r"Programs\antigravity\Antigravity.exe"));
        candidates.push(local.join(r"Programs\Antigravity\Antigravity.exe"));
    }
    if let Some(pf) = env_path("ProgramFiles") {
        candidates.push(pf.join(r"Antigravity\Antigravity.exe"));
    }
    let path = find_first_existing(&candidates)
        .or_else(|| find_in_uninstall_registry(&["antigravity"], "Antigravity.exe"))
        .or_else(|| find_in_path("Antigravity.exe"))?;
    Some(DetectedAgent {
        id: "antigravity".into(),
        name: "Antigravity IDE".into(),
        exe_path: path.to_string_lossy().into_owned(),
        args: Vec::new(),
        proxy_children: true,
        is_uwp: false,
        uwp_package_name: String::new(),
        uwp_aumid: String::new(),
        isolated_profile: None,
        source: "本地安装".into(),
    })
}

fn detect_claude_desktop(uwp_apps: &[InstalledUwpApp]) -> Option<DetectedAgent> {
    if let Some(app) = find_uwp_by_prefix(uwp_apps, "Claude_")
        .or_else(|| find_uwp_by_prefix(uwp_apps, "Anthropic.Claude_"))
    {
        return Some(DetectedAgent {
            id: "claude-desktop".into(),
            name: "Claude Desktop".into(),
            exe_path: app.launch_path.clone(),
            args: Vec::new(),
            proxy_children: true,
            is_uwp: true,
            uwp_package_name: app.package_family_name.clone(),
            uwp_aumid: app.aumid.clone(),
            isolated_profile: None,
            source: "Microsoft Store (UWP)".into(),
        });
    }

    let mut candidates = Vec::new();
    if let Some(local) = env_path("LOCALAPPDATA") {
        if let Some(squirrel) = find_squirrel_exe(&local.join("AnthropicClaude"), "claude.exe") {
            candidates.push(squirrel);
        }
        candidates.push(local.join(r"Programs\Claude\Claude.exe"));
        candidates.push(local.join(r"Programs\claude-desktop\Claude.exe"));
    }
    if let Some(pf) = env_path("ProgramFiles") {
        candidates.push(pf.join(r"Claude\Claude.exe"));
    }
    let path = find_first_existing(&candidates)
        .or_else(|| find_in_uninstall_registry(&["claude"], "claude.exe"))?;
    Some(DetectedAgent {
        id: "claude-desktop".into(),
        name: "Claude Desktop".into(),
        exe_path: path.to_string_lossy().into_owned(),
        args: Vec::new(),
        proxy_children: true,
        is_uwp: false,
        uwp_package_name: String::new(),
        uwp_aumid: String::new(),
        isolated_profile: None,
        source: "本地安装".into(),
    })
}

fn detect_claude_code() -> Option<DetectedAgent> {
    let mut candidates = Vec::new();
    if let Some(profile) = env_path("USERPROFILE") {
        candidates.push(profile.join(r".local\bin\claude.exe"));
    }
    let path = find_first_existing(&candidates).or_else(|| find_in_path("claude.exe"))?;
    Some(DetectedAgent {
        id: "claude-code".into(),
        name: "Claude Code (CLI)".into(),
        exe_path: path.to_string_lossy().into_owned(),
        args: Vec::new(),
        proxy_children: true,
        is_uwp: false,
        uwp_package_name: String::new(),
        uwp_aumid: String::new(),
        isolated_profile: None,
        source: "CLI".into(),
    })
}

fn detect_codex_cli() -> Option<DetectedAgent> {
    let mut candidates = Vec::new();
    if let Some(local) = env_path("LOCALAPPDATA") {
        candidates.push(local.join(r"Programs\OpenAI\Codex\bin\codex.exe"));
    }
    let path = find_first_existing(&candidates).or_else(|| find_in_path("codex.exe"))?;
    Some(DetectedAgent {
        id: "codex-cli".into(),
        name: "Codex CLI".into(),
        exe_path: path.to_string_lossy().into_owned(),
        args: Vec::new(),
        proxy_children: true,
        is_uwp: false,
        uwp_package_name: String::new(),
        uwp_aumid: String::new(),
        isolated_profile: None,
        source: "CLI".into(),
    })
}

fn detect_cursor() -> Option<DetectedAgent> {
    let mut candidates = Vec::new();
    if let Some(local) = env_path("LOCALAPPDATA") {
        candidates.push(local.join(r"Programs\cursor\Cursor.exe"));
    }
    if let Some(pf) = env_path("ProgramFiles") {
        candidates.push(pf.join(r"cursor\Cursor.exe"));
        candidates.push(pf.join(r"Cursor\Cursor.exe"));
    }
    let path = find_first_existing(&candidates)
        .or_else(|| find_in_uninstall_registry(&["cursor"], "Cursor.exe"))?;
    Some(DetectedAgent {
        id: "cursor".into(),
        name: "Cursor".into(),
        exe_path: path.to_string_lossy().into_owned(),
        args: Vec::new(),
        proxy_children: true,
        is_uwp: false,
        uwp_package_name: String::new(),
        uwp_aumid: String::new(),
        isolated_profile: None,
        source: "本地安装".into(),
    })
}

fn detect_windsurf() -> Option<DetectedAgent> {
    let mut candidates = Vec::new();
    if let Some(local) = env_path("LOCALAPPDATA") {
        candidates.push(local.join(r"Programs\Windsurf\Windsurf.exe"));
    }
    if let Some(pf) = env_path("ProgramFiles") {
        candidates.push(pf.join(r"Windsurf\Windsurf.exe"));
    }
    let path = find_first_existing(&candidates)
        .or_else(|| find_in_uninstall_registry(&["windsurf"], "Windsurf.exe"))?;
    Some(DetectedAgent {
        id: "windsurf".into(),
        name: "Windsurf".into(),
        exe_path: path.to_string_lossy().into_owned(),
        args: Vec::new(),
        proxy_children: true,
        is_uwp: false,
        uwp_package_name: String::new(),
        uwp_aumid: String::new(),
        isolated_profile: None,
        source: "本地安装".into(),
    })
}

fn detect_trae() -> Option<DetectedAgent> {
    let mut candidates = Vec::new();
    if let Some(local) = env_path("LOCALAPPDATA") {
        candidates.push(local.join(r"Programs\Trae\Trae.exe"));
        candidates.push(local.join(r"Programs\Trae CN\Trae CN.exe"));
    }
    if let Some(pf) = env_path("ProgramFiles") {
        candidates.push(pf.join(r"Trae\Trae.exe"));
        candidates.push(pf.join(r"Trae CN\Trae CN.exe"));
    }
    let path = find_first_existing(&candidates)
        .or_else(|| find_in_uninstall_registry(&["trae"], "Trae.exe"))?;
    Some(DetectedAgent {
        id: "trae".into(),
        name: "Trae".into(),
        exe_path: path.to_string_lossy().into_owned(),
        args: Vec::new(),
        proxy_children: true,
        is_uwp: false,
        uwp_package_name: String::new(),
        uwp_aumid: String::new(),
        isolated_profile: None,
        source: "本地安装".into(),
    })
}

fn detect_kiro() -> Option<DetectedAgent> {
    let mut candidates = Vec::new();
    if let Some(local) = env_path("LOCALAPPDATA") {
        candidates.push(local.join(r"Programs\Kiro\Kiro.exe"));
    }
    if let Some(pf) = env_path("ProgramFiles") {
        candidates.push(pf.join(r"Kiro\Kiro.exe"));
    }
    let path = find_first_existing(&candidates)
        .or_else(|| find_in_uninstall_registry(&["kiro"], "Kiro.exe"))?;
    Some(DetectedAgent {
        id: "kiro".into(),
        name: "Kiro".into(),
        exe_path: path.to_string_lossy().into_owned(),
        args: Vec::new(),
        proxy_children: true,
        is_uwp: false,
        uwp_package_name: String::new(),
        uwp_aumid: String::new(),
        isolated_profile: None,
        source: "本地安装".into(),
    })
}

fn detect_chatgpt_desktop(uwp_apps: &[InstalledUwpApp]) -> Option<DetectedAgent> {
    let app = find_uwp_by_prefix(uwp_apps, "OpenAI.ChatGPT-Desktop_")?;
    Some(DetectedAgent {
        id: "chatgpt-desktop".into(),
        name: "ChatGPT Desktop".into(),
        exe_path: app.launch_path.clone(),
        args: Vec::new(),
        proxy_children: true,
        is_uwp: true,
        uwp_package_name: app.package_family_name.clone(),
        uwp_aumid: app.aumid.clone(),
        isolated_profile: None,
        source: "Microsoft Store (UWP)".into(),
    })
}

fn detect_gemini_desktop() -> Option<DetectedAgent> {
    let mut candidates = Vec::new();
    if let Some(local) = env_path("LOCALAPPDATA") {
        if let Some(squirrel) = find_squirrel_exe(&local.join(r"Google\Gemini"), "Gemini.exe") {
            candidates.push(squirrel);
        }
    }
    let path = find_first_existing(&candidates)
        .or_else(|| find_in_uninstall_registry(&["gemini"], "Gemini.exe"))?;
    Some(DetectedAgent {
        id: "gemini-desktop".into(),
        name: "Gemini".into(),
        exe_path: path.to_string_lossy().into_owned(),
        args: Vec::new(),
        proxy_children: true,
        is_uwp: false,
        uwp_package_name: String::new(),
        uwp_aumid: String::new(),
        isolated_profile: None,
        source: "本地安装".into(),
    })
}

pub(crate) fn resolve_gemini_launcher(path: &Path) -> Option<PathBuf> {
    let root = env_path("LOCALAPPDATA")?.join(r"Google\Gemini");
    resolve_gemini_in(&root, path)
}

pub(crate) fn resolve_squirrel_versioned_exe(path: &Path) -> Option<PathBuf> {
    let exe_name = path.file_name()?.to_str()?;
    let base_dir = path.parent()?;
    if base_dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with("app-"))
    {
        return None;
    }
    find_latest_app_subdir_exe(base_dir, exe_name)
}

fn find_latest_app_subdir_exe(root: &Path, exe_name: &str) -> Option<PathBuf> {
    fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let dir = entry.path();
            let version = squirrel_version(&dir)?;
            let executable = dir.join(exe_name);
            is_exe(&executable).then_some((version, executable))
        })
        .max()
        .map(|(_, executable)| executable)
}

fn resolve_gemini_in(root: &Path, path: &Path) -> Option<PathBuf> {
    let launcher = root.join("Gemini.exe");
    let app_dir = path.parent()?;
    let is_stale_version = !path.is_file()
        && app_dir
            .parent()
            .is_some_and(|parent| parent.as_os_str().eq_ignore_ascii_case(root.as_os_str()))
        && squirrel_version(app_dir).is_some()
        && path.file_name()?.eq_ignore_ascii_case("Gemini.exe");
    if !launcher.as_os_str().eq_ignore_ascii_case(path.as_os_str()) && !is_stale_version {
        return None;
    }

    find_latest_app_subdir_exe(root, "Gemini.exe")
}

fn squirrel_version(dir: &Path) -> Option<Vec<u32>> {
    dir.file_name()?
        .to_str()?
        .strip_prefix("app-")?
        .split('.')
        .map(|part| part.parse().ok())
        .collect()
}

fn detect_chrome() -> Option<DetectedAgent> {
    let mut candidates = Vec::new();
    if let Some(pf) = env_path("ProgramFiles") {
        candidates.push(pf.join(r"Google\Chrome\Application\chrome.exe"));
    }
    if let Some(pf86) = env_path("ProgramFiles(x86)") {
        candidates.push(pf86.join(r"Google\Chrome\Application\chrome.exe"));
    }
    if let Some(local) = env_path("LOCALAPPDATA") {
        candidates.push(local.join(r"Google\Chrome\Application\chrome.exe"));
    }
    let path = find_first_existing(&candidates)
        .or_else(|| find_in_uninstall_registry(&["google chrome"], "chrome.exe"))?;
    Some(DetectedAgent {
        id: "google-chrome".into(),
        name: "Google Chrome".into(),
        exe_path: path.to_string_lossy().into_owned(),
        args: Vec::new(),
        proxy_children: true,
        is_uwp: false,
        uwp_package_name: String::new(),
        uwp_aumid: String::new(),
        isolated_profile: Some(false),
        source: "本地安装".into(),
    })
}

fn find_uwp_by_prefix<'a>(
    apps: &'a [InstalledUwpApp],
    prefix: &str,
) -> Option<&'a InstalledUwpApp> {
    let lower_prefix = prefix.to_ascii_lowercase();
    apps.iter().find(|app| {
        app.package_family_name
            .to_ascii_lowercase()
            .starts_with(&lower_prefix)
    })
}

pub(crate) fn env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn find_first_existing(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find(|path| is_exe(path)).cloned()
}

fn find_squirrel_exe(base_dir: &Path, exe_name: &str) -> Option<PathBuf> {
    if let Some(versioned) = find_latest_app_subdir_exe(base_dir, exe_name) {
        return Some(versioned);
    }
    let top = base_dir.join(exe_name);
    is_exe(&top).then_some(top)
}

pub(crate) fn find_in_path(exe_name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(exe_name);
        if is_exe(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_exe(path: &Path) -> bool {
    path.is_absolute()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        && (path.is_file() || uwp_helper::is_app_exec_alias(path))
}

fn find_in_uninstall_registry(keywords: &[&str], exe_name: &str) -> Option<PathBuf> {
    let hives = [
        (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
    ];

    for (hive, subkey_str) in hives {
        let wide_subkey: Vec<u16> = subkey_str.encode_utf16().chain([0]).collect();
        let mut root: HKEY = null_mut();
        if unsafe { RegOpenKeyExW(hive, wide_subkey.as_ptr(), 0, KEY_READ, &mut root) }
            != ERROR_SUCCESS
        {
            continue;
        }
        let root = RegKey(root);
        let mut index = 0u32;
        loop {
            let mut name_buf = [0u16; 256];
            let mut name_len = name_buf.len() as u32;
            let result = unsafe {
                RegEnumKeyExW(
                    root.0,
                    index,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            index += 1;
            if result == ERROR_NO_MORE_ITEMS {
                break;
            }
            if result != ERROR_SUCCESS {
                continue;
            }
            let key_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let display_name = read_reg_string(root.0, &key_name, "DisplayName")
                .unwrap_or_default()
                .to_ascii_lowercase();
            let key_lower = key_name.to_ascii_lowercase();
            if !keywords
                .iter()
                .any(|kw| display_name.contains(kw) || key_lower.contains(kw))
            {
                continue;
            }
            if let Some(location) = read_reg_string(root.0, &key_name, "InstallLocation") {
                let candidate = PathBuf::from(location.trim().trim_matches('"')).join(exe_name);
                if is_exe(&candidate) {
                    return Some(candidate);
                }
            }
            if let Some(icon) = read_reg_string(root.0, &key_name, "DisplayIcon") {
                if let Some(candidate) = parse_display_icon_exe(&icon, exe_name) {
                    if is_exe(&candidate) {
                        return Some(candidate);
                    }
                }
            }
        }
    }
    None
}

fn parse_display_icon_exe(raw: &str, expected_exe: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    let without_index = trimmed
        .split_once(',')
        .map_or(trimmed, |(path, _)| path)
        .trim()
        .trim_matches('"');
    let path = PathBuf::from(without_index);
    if path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(expected_exe))
    {
        Some(path)
    } else {
        None
    }
}

fn read_reg_string(parent: HKEY, subkey: &str, value_name: &str) -> Option<String> {
    let wide_subkey: Vec<u16> = subkey.encode_utf16().chain([0]).collect();
    let wide_value: Vec<u16> = value_name.encode_utf16().chain([0]).collect();
    let mut size = 0u32;
    let status = unsafe {
        RegGetValueW(
            parent,
            wide_subkey.as_ptr(),
            wide_value.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut size,
        )
    };
    if status != ERROR_SUCCESS || size < 2 {
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let status = unsafe {
        RegGetValueW(
            parent,
            wide_subkey.as_ptr(),
            wide_value.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_display_icon_with_quotes_and_index() {
        let parsed = parse_display_icon_exe(
            r#""C:\Users\Test\AppData\Local\Programs\antigravity\Antigravity.exe",0"#,
            "Antigravity.exe",
        );
        assert_eq!(
            parsed,
            Some(PathBuf::from(
                r"C:\Users\Test\AppData\Local\Programs\antigravity\Antigravity.exe"
            ))
        );
    }

    #[test]
    fn codex_uwp_prefix_ignores_primary_runtime() {
        let apps = vec![
            InstalledUwpApp {
                display_name: "Codex Primary Runtime".into(),
                package_family_name: "OpenAI.CodexPrimaryRuntime.v26-1209-891-0_3k8sg7r9htsxt"
                    .into(),
                package_full_name:
                    "OpenAI.CodexPrimaryRuntime.v26-1209-891-0_26.1209.891.0_x64__3k8sg7r9htsxt"
                        .into(),
                aumid: String::new(),
                install_location: r"C:\Program Files\WindowsApps\runtime".into(),
                executable_path: r"C:\Program Files\WindowsApps\runtime\runtime.exe".into(),
                alias_path: None,
                launch_path: r"C:\Program Files\WindowsApps\runtime\runtime.exe".into(),
            },
            InstalledUwpApp {
                display_name: "ChatGPT".into(),
                package_family_name: "OpenAI.Codex_2p2nqsd0c76g0".into(),
                package_full_name: "OpenAI.Codex_26.1201.5006.0_x64__2p2nqsd0c76g0".into(),
                aumid: "OpenAI.Codex_2p2nqsd0c76g0!App".into(),
                install_location: r"C:\Program Files\WindowsApps\OpenAI.Codex".into(),
                executable_path: r"C:\Program Files\WindowsApps\OpenAI.Codex\app\ChatGPT.exe"
                    .into(),
                alias_path: Some(
                    r"C:\Users\Test\AppData\Local\Microsoft\WindowsApps\OpenAI.Codex_2p2nqsd0c76g0\chatgpt-desktop.exe"
                        .into(),
                ),
                launch_path:
                    r"C:\Users\Test\AppData\Local\Microsoft\WindowsApps\OpenAI.Codex_2p2nqsd0c76g0\chatgpt-desktop.exe"
                        .into(),
            },
        ];
        let codex = detect_codex_desktop(&apps).unwrap();
        assert_eq!(codex.uwp_package_name, "OpenAI.Codex_2p2nqsd0c76g0");
        assert_eq!(codex.uwp_aumid, "OpenAI.Codex_2p2nqsd0c76g0!App");
        assert!(codex.is_uwp);
        assert!(codex.exe_path.ends_with("chatgpt-desktop.exe"));
    }

    #[test]
    fn detected_agents_have_valid_launch_targets() {
        let detected = detect_agents();
        for item in detected {
            let config = crate::agents::AgentConfig {
                id: item.id.clone(),
                name: item.name.clone(),
                exe_path: item.exe_path.clone(),
                args: item.args.clone(),
                proxy_children: item.proxy_children,
                is_uwp: item.is_uwp,
                uwp_package_name: item.uwp_package_name.clone(),
                uwp_aumid: item.uwp_aumid.clone(),
                isolated_profile: item.isolated_profile,
            };
            assert!(
                crate::agents::executable(&config.exe_path).is_ok(),
                "invalid exe_path for {}: {}",
                config.id,
                config.exe_path
            );
            if config.is_uwp {
                assert!(
                    uwp_helper::validate_package(&config.uwp_package_name).is_ok(),
                    "invalid uwp package for {}: {}",
                    config.id,
                    config.uwp_package_name
                );
            }
            let resolved = crate::proxylane::resolve_launch_target(&config).unwrap_or_else(|err| {
                panic!("failed to resolve launch target for {}: {err}", config.id)
            });
            assert!(resolved.primary_identity.is_absolute());
        }
    }

    #[test]
    fn resolves_gemini_launcher_and_removed_versions_to_current_app() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let launcher = root.join("Gemini.exe");
        let older = root.join("app-1.9.0/Gemini.exe");
        let current = root.join("app-1.26.0/Gemini.exe");
        for exe in [&older, &current] {
            fs::create_dir_all(exe.parent().unwrap()).unwrap();
            fs::write(exe, []).unwrap();
        }
        fs::create_dir(root.join("app-2.0.0")).unwrap();

        assert_eq!(resolve_gemini_in(root, &launcher), Some(current.clone()));
        assert_eq!(
            resolve_gemini_in(root, &root.join("app-1.8.0/Gemini.exe")),
            Some(current)
        );
        assert_eq!(resolve_gemini_in(root, &older), None);
        assert_eq!(resolve_gemini_in(root, &root.join("Custom.exe")), None);
    }
}
