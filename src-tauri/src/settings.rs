use crate::config_gen;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    net::{Ipv4Addr, Ipv6Addr},
    path::Path,
};
use tempfile::NamedTempFile;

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
    let path = dir.join(SETTINGS_FILE);
    match fs::read(&path) {
        Ok(bytes) => {
            let mut settings: AppSettings = serde_json::from_slice(&bytes).map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "无法读取 settings.json，请检查配置文件格式。",
                )
            })?;
            validate_mixed_port(settings.mixed_port)?;
            settings.direct_rules = clean_and_validate_direct_rules(&settings.direct_rules)?.0;
            Ok(settings)
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            let existing_yaml = config_gen::read(dir)?;
            let migrated_sub = config_gen::subscription(existing_yaml.as_deref())?;
            let settings = AppSettings {
                subscription_url: migrated_sub,
                auto_start_on_boot: crate::autostart::is_enabled(),
                ..AppSettings::default()
            };
            save(dir, &settings)?;
            Ok(settings)
        }
        Err(err) => Err(err),
    }
}

pub fn save(dir: &Path, settings: &AppSettings) -> io::Result<()> {
    validate_mixed_port(settings.mixed_port)?;
    let _ = clean_and_validate_direct_rules(&settings.direct_rules)?;
    if let Some(url) = settings.subscription_url.as_deref() {
        validate_subscription(url)?;
    }

    fs::create_dir_all(dir)?;
    let mut temp = NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(temp.as_file_mut(), settings)?;
    temp.write_all(b"\n")?;
    temp.as_file().sync_all()?;
    temp.persist(dir.join(SETTINGS_FILE))
        .map_err(|err| err.error)?;
    Ok(())
}

pub fn validate_mixed_port(port: u16) -> io::Result<u16> {
    if port < 1024 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "混合代理端口必须在 1024 到 65535 之间。",
        ));
    }
    Ok(port)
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

/// Validates user direct-bypass entries and returns `(cleaned_user_entries, compiled_mihomo_rules)`.
pub fn clean_and_validate_direct_rules(raw: &[String]) -> io::Result<(Vec<String>, Vec<String>)> {
    let mut cleaned = Vec::new();
    let mut compiled = Vec::new();
    for item in raw {
        let trimmed = item.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.chars().any(|ch| ch.is_control()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "直连规则不能包含控制字符或换行。",
            ));
        }
        let mihomo_rule = compile_single_direct_rule(trimmed)?;
        if !cleaned
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(trimmed))
        {
            cleaned.push(trimmed.to_owned());
            compiled.push(mihomo_rule);
        }
    }
    Ok((cleaned, compiled))
}

fn compile_single_direct_rule(entry: &str) -> io::Result<String> {
    if let Some((kind, rest)) = entry.split_once(',') {
        let kind_upper = kind.trim().to_ascii_uppercase();
        let target = rest
            .split(',')
            .next()
            .map(str::trim)
            .unwrap_or_default();
        return match kind_upper.as_str() {
            "DOMAIN" | "DOMAIN-SUFFIX" => {
                validate_domain_token(target)?;
                Ok(format!("{kind_upper},{target},DIRECT"))
            }
            "DOMAIN-KEYWORD" => {
                validate_keyword_token(target)?;
                Ok(format!("DOMAIN-KEYWORD,{target},DIRECT"))
            }
            "IP-CIDR" => {
                let cidr = normalize_ipv4_cidr(target)?;
                Ok(format!("IP-CIDR,{cidr},DIRECT,no-resolve"))
            }
            "IP-CIDR6" => {
                let cidr = normalize_ipv6_cidr(target)?;
                Ok(format!("IP-CIDR6,{cidr},DIRECT,no-resolve"))
            }
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("不支持的直连规则类型「{kind}」，仅支持域名、IP 段或 DOMAIN/DOMAIN-SUFFIX/DOMAIN-KEYWORD/IP-CIDR。"),
            )),
        };
    }

    if let Ok(cidr) = normalize_ipv4_cidr(entry) {
        return Ok(format!("IP-CIDR,{cidr},DIRECT,no-resolve"));
    }
    if let Ok(cidr6) = normalize_ipv6_cidr(entry) {
        return Ok(format!("IP-CIDR6,{cidr6},DIRECT,no-resolve"));
    }

    if let Some(exact) = entry.strip_prefix("full:") {
        let domain = exact.trim();
        validate_domain_token(domain)?;
        return Ok(format!("DOMAIN,{domain},DIRECT"));
    }
    if let Some(kw) = entry.strip_prefix("keyword:") {
        let token = kw.trim();
        validate_keyword_token(token)?;
        return Ok(format!("DOMAIN-KEYWORD,{token},DIRECT"));
    }

    let suffix = entry
        .strip_prefix("*.")
        .or_else(|| entry.strip_prefix('.'))
        .unwrap_or(entry)
        .trim();
    validate_domain_token(suffix)?;
    Ok(format!("DOMAIN-SUFFIX,{suffix},DIRECT"))
}

fn validate_domain_token(domain: &str) -> io::Result<()> {
    let valid = !domain.is_empty()
        && domain.len() <= 253
        && !domain.starts_with('-')
        && !domain.ends_with('-')
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        });
    if !valid {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("无效的直连域名或 IP 规则：「{domain}」。"),
        ));
    }
    Ok(())
}

fn validate_keyword_token(token: &str) -> io::Result<()> {
    let valid = !token.is_empty()
        && token.len() <= 128
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    if !valid {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("无效的域名关键字规则：「{token}」。"),
        ));
    }
    Ok(())
}

fn normalize_ipv4_cidr(value: &str) -> io::Result<String> {
    if let Some((ip_part, prefix_part)) = value.split_once('/') {
        let ip: Ipv4Addr = ip_part.parse().map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, format!("无效的 IPv4 地址：{value}"))
        })?;
        let prefix: u8 = prefix_part.parse().map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, format!("无效的网段掩码：{value}"))
        })?;
        if prefix > 32 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("IPv4 掩码超出范围：{value}"),
            ));
        }
        Ok(format!("{ip}/{prefix}"))
    } else {
        let ip: Ipv4Addr = value
            .parse()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "not ipv4"))?;
        Ok(format!("{ip}/32"))
    }
}

fn normalize_ipv6_cidr(value: &str) -> io::Result<String> {
    if let Some((ip_part, prefix_part)) = value.split_once('/') {
        let ip: Ipv6Addr = ip_part.parse().map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, format!("无效的 IPv6 地址：{value}"))
        })?;
        let prefix: u8 = prefix_part.parse().map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, format!("无效的 IPv6 掩码：{value}"))
        })?;
        if prefix > 128 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("IPv6 掩码超出范围：{value}"),
            ));
        }
        Ok(format!("{ip}/{prefix}"))
    } else {
        let ip: Ipv6Addr = value
            .parse()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "not ipv6"))?;
        Ok(format!("{ip}/128"))
    }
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

        let loaded = load(dir.path()).unwrap();
        assert_eq!(loaded.subscription_url.as_deref(), Some(url));
        assert_eq!(loaded.mixed_port, DEFAULT_MIXED_PORT);
        assert!(dir.path().join("settings.json").is_file());

        let public = loaded.to_public();
        assert!(public.has_subscription);
        assert_eq!(public.subscription_host.as_deref(), Some("sub.example.com"));
    }

    #[test]
    fn compiles_shorthand_and_explicit_direct_rules_while_rejecting_injections() {
        let raw = vec![
            "  gitlab.corp.internal ".into(),
            "*.dev.company.cn".into(),
            "172.22.0.0/16".into(),
            "10.8.0.5".into(),
            "fd00::/8".into(),
            "DOMAIN,exact.internal.local,DIRECT".into(),
            "keyword:intranet".into(),
        ];
        let (cleaned, compiled) = clean_and_validate_direct_rules(&raw).unwrap();
        assert_eq!(cleaned.len(), 7);
        assert_eq!(
            compiled,
            vec![
                "DOMAIN-SUFFIX,gitlab.corp.internal,DIRECT",
                "DOMAIN-SUFFIX,dev.company.cn,DIRECT",
                "IP-CIDR,172.22.0.0/16,DIRECT,no-resolve",
                "IP-CIDR,10.8.0.5/32,DIRECT,no-resolve",
                "IP-CIDR6,fd00::/8,DIRECT,no-resolve",
                "DOMAIN,exact.internal.local,DIRECT",
                "DOMAIN-KEYWORD,intranet,DIRECT",
            ]
        );

        for invalid in [
            "bad domain with spaces",
            "evil.com\n- MATCH,DIRECT",
            "172.16.0.0/99",
            "SCRIPT,evil,DIRECT",
        ] {
            assert!(
                clean_and_validate_direct_rules(&[invalid.into()]).is_err(),
                "should reject {invalid}"
            );
        }
    }

    #[test]
    fn deserializes_legacy_settings_with_updater_defaults() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(SETTINGS_FILE),
            r#"{"mixedPort":10818,"routingMode":"global","directRules":[],"autoStartOnBoot":false,"autoStartCore":true}"#,
        )
        .unwrap();

        let loaded = load(dir.path()).unwrap();
        assert!(loaded.auto_check_updates);
        assert_eq!(loaded.skipped_update_version, None);
        assert_eq!(loaded.last_update_check_at, None);
        assert!(loaded.to_public().auto_check_updates);
    }
}
