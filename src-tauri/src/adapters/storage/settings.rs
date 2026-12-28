use crate::adapters::storage::{config, paths};
pub use aph_rules::settings::{clean_and_validate_direct_rules, validate_mixed_port};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

pub const DEFAULT_MIXED_PORT: u16 = 10818;
const SETTINGS_FILE: &str = "settings.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoutingMode {
    #[default]
    Global,
    BypassCn,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default)]
    pub revision: u64,
    #[serde(default = "default_mixed_port")]
    pub mixed_port: u16,
    #[serde(default)]
    pub subscription_url: Option<String>,
    #[serde(default = "default_selected_node")]
    pub selected_node: Option<String>,
    #[serde(default)]
    pub routing_mode: RoutingMode,
    #[serde(default)]
    pub direct_rules: Vec<String>,
    #[serde(default)]
    pub auto_start_on_boot: bool,
    #[serde(default)]
    pub auto_start_core: bool,
    #[serde(default = "default_auto_check_updates")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub skipped_update_version: Option<String>,
    #[serde(default)]
    pub last_update_check_at: Option<u64>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            revision: 0,
            mixed_port: DEFAULT_MIXED_PORT,
            subscription_url: None,
            selected_node: default_selected_node(),
            routing_mode: RoutingMode::Global,
            direct_rules: Vec::new(),
            auto_start_on_boot: false,
            auto_start_core: false,
            auto_check_updates: default_auto_check_updates(),
            skipped_update_version: None,
            last_update_check_at: None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPublic {
    pub revision: u64,
    pub mixed_port: u16,
    pub has_subscription: bool,
    pub subscription_host: Option<String>,
    pub selected_node: Option<String>,
    pub routing_mode: RoutingMode,
    pub direct_rules: Vec<String>,
    pub auto_start_on_boot: bool,
    pub auto_start_core: bool,
    pub auto_check_updates: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    pub expected_revision: u64,
    pub mixed_port: u16,
    pub routing_mode: RoutingMode,
    pub direct_rules: Vec<String>,
    pub auto_start_on_boot: bool,
    pub auto_start_core: bool,
    #[serde(default = "default_auto_check_updates")]
    pub auto_check_updates: bool,
}

fn default_mixed_port() -> u16 {
    DEFAULT_MIXED_PORT
}

fn default_selected_node() -> Option<String> {
    Some("Agent-Auto".to_owned())
}

fn default_auto_check_updates() -> bool {
    true
}

impl AppSettings {
    pub fn to_public(&self) -> SettingsPublic {
        let subscription_host = self
            .subscription_url
            .as_deref()
            .and_then(|raw| reqwest::Url::parse(raw).ok())
            .and_then(|url| url.host_str().map(str::to_owned));
        SettingsPublic {
            revision: self.revision,
            mixed_port: self.mixed_port,
            has_subscription: self.subscription_url.is_some(),
            subscription_host,
            selected_node: self.selected_node.clone(),
            routing_mode: self.routing_mode,
            direct_rules: self.direct_rules.clone(),
            auto_start_on_boot: self.auto_start_on_boot,
            auto_start_core: self.auto_start_core,
            auto_check_updates: self.auto_check_updates,
        }
    }
}

pub fn load(dir: &Path) -> io::Result<AppSettings> {
    read_file(&paths::config(dir).join(SETTINGS_FILE))
}

pub(crate) fn read_file(path: &Path) -> io::Result<AppSettings> {
    let mut settings: AppSettings = serde_json::from_slice(&fs::read(path)?).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "无法读取 settings.json，请检查配置文件格式。",
        )
    })?;
    validate_mixed_port(settings.mixed_port)?;
    settings.direct_rules = clean_and_validate_direct_rules(&settings.direct_rules)?.0;
    if let Some(url) = &settings.subscription_url {
        validate_subscription(url)?;
    }
    Ok(settings)
}

pub fn save(dir: &Path, settings: &AppSettings) -> io::Result<()> {
    validate_mixed_port(settings.mixed_port)?;
    let _ = clean_and_validate_direct_rules(&settings.direct_rules)?;
    if let Some(url) = settings.subscription_url.as_deref() {
        validate_subscription(url)?;
    }

    config::persist(&paths::config(dir).join(SETTINGS_FILE), settings)
}

pub fn validate_subscription(input: &str) -> io::Result<&str> {
    let input = input.trim();
    let valid = input.split_once("://").is_some_and(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
    }) && !input
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control())
        && reqwest::Url::parse(input).is_ok_and(|url| {
            matches!(url.scheme(), "https" | "http")
                && url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
        });
    if !valid {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "请输入有效的 HTTP 或 HTTPS 订阅链接。",
        ));
    }
    Ok(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_existing_config_yaml_subscription_into_settings_json() {
        let dir = tempfile::tempdir().unwrap();
        let url = "https://sub.example.com/api/v1/client/subscribe?token=secret123";
        let legacy_yaml = format!("proxy-providers:\n  jms-2:\n    url: {url}\n");
        fs::write(dir.path().join("config.yaml"), legacy_yaml).unwrap();

        crate::application::bootstrap::prepare(dir.path()).unwrap();
        let loaded = load(dir.path()).unwrap();
        assert_eq!(loaded.subscription_url.as_deref(), Some(url));
        assert_eq!(loaded.mixed_port, DEFAULT_MIXED_PORT);
        assert!(paths::config(dir.path()).join("settings.json").is_file());

        let public = loaded.to_public();
        assert!(public.has_subscription);
        assert_eq!(public.subscription_host.as_deref(), Some("sub.example.com"));
    }

    #[test]
    fn deserializes_legacy_settings_with_updater_defaults() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(SETTINGS_FILE),
            r#"{"mixedPort":10818,"routingMode":"global","directRules":[],"autoStartOnBoot":false,"autoStartCore":true}"#,
        )
        .unwrap();

        crate::application::bootstrap::prepare(dir.path()).unwrap();
        let loaded = load(dir.path()).unwrap();
        assert!(loaded.auto_check_updates);
        assert_eq!(loaded.skipped_update_version, None);
        assert_eq!(loaded.last_update_check_at, None);
        assert!(loaded.to_public().auto_check_updates);
    }
}
