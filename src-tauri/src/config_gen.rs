use crate::settings::{self, RoutingMode};
use serde::Deserialize;
use serde_json::json;
use std::{collections::BTreeMap, fs, io, path::Path};

pub const JMS_PROVIDER: &str = "jms";
pub const HEALTH_URL: &str = "https://www.gstatic.com/generate_204";
pub const GEMINI_HEALTH_URL: &str = "https://gemini.google.com/robots.txt";
pub const GEMINI_AUTO_GROUP: &str = "Gemini-Auto";
const GEMINI_ROUTED_DOMAINS: &[&str] = &[
    "gemini.google.com",
    "bard.google.com",
    "robinfrontend-pa.googleapis.com",
];
const CN_DOMAIN_RULES_URL: &str =
    "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geosite/cn.yaml";
const CN_IP_RULES_URL: &str =
    "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geoip/cn.yaml";

const DEFAULT_NAMESERVERS: &[&str] = &["223.5.5.5", "119.29.29.29"];
const DIRECT_NAMESERVERS: &[&str] = &[
    "https://223.5.5.5/dns-query",
    "https://1.12.12.12/dns-query",
    "system",
];

const PRIVATE_SKIP_CIDRS: &[&str] = &[
    "127.0.0.0/8",
    "10.0.0.0/8",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "100.64.0.0/10",
    "169.254.0.0/16",
    "::1/128",
    "fc00::/7",
    "fe80::/10",
];

const BUILTIN_LAN_RULES: &[&str] = &[
    "DOMAIN-SUFFIX,localhost,DIRECT",
    "DOMAIN-SUFFIX,local,DIRECT",
    "DOMAIN-SUFFIX,lan,DIRECT",
    "DOMAIN-SUFFIX,internal,DIRECT",
    "DOMAIN-SUFFIX,home.arpa,DIRECT",
    "DOMAIN-SUFFIX,test,DIRECT",
    "IP-CIDR,127.0.0.0/8,DIRECT,no-resolve",
    "IP-CIDR,10.0.0.0/8,DIRECT,no-resolve",
    "IP-CIDR,172.16.0.0/12,DIRECT,no-resolve",
    "IP-CIDR,192.168.0.0/16,DIRECT,no-resolve",
    "IP-CIDR,100.64.0.0/10,DIRECT,no-resolve",
    "IP-CIDR,169.254.0.0/16,DIRECT,no-resolve",
    "IP-CIDR,224.0.0.0/4,DIRECT,no-resolve",
    "IP-CIDR,255.255.255.255/32,DIRECT,no-resolve",
    "IP-CIDR6,::1/128,DIRECT,no-resolve",
    "IP-CIDR6,fc00::/7,DIRECT,no-resolve",
    "IP-CIDR6,fe80::/10,DIRECT,no-resolve",
];

// Reject public UDP/443 (QUIC/HTTP3) so Chromium/Electron clients (e.g. Gemini, Chrome)
// immediately fall back to reliable TCP/HTTP2 instead of stalling on UDP-unfriendly relays.
const QUIC_REJECT_RULE: &str = "AND,((NETWORK,UDP),(DST-PORT,443)),REJECT";

const BUILTIN_CN_SUFFIXES: &[&str] = &[
    "cn",
    "aliyun.com",
    "aliyuncs.com",
    "alicdn.com",
    "npmmirror.com",
    "taobao.com",
    "taobao.org",
    "tmall.com",
    "tsinghua.edu.cn",
    "ustc.edu.cn",
    "sjtu.edu.cn",
    "zju.edu.cn",
    "tencent.com",
    "qq.com",
    "myqcloud.com",
    "qcloud.com",
    "gtimg.cn",
    "huaweicloud.com",
    "feishu.cn",
    "larksuite.com",
    "dingtalk.com",
    "baidu.com",
    "bdstatic.com",
    "163.com",
    "126.com",
    "126.net",
    "bilibili.com",
    "hdslb.com",
    "jd.com",
    "360buyimg.com",
    "gitee.com",
    "oschina.net",
    "csdn.net",
    "zhihu.com",
    "doubao.com",
    "volces.com",
    "deepseek.com",
    "moonshot.cn",
];

pub struct RenderParams<'a> {
    pub mixed_port: u16,
    pub controller_port: u16,
    pub subscription: Option<&'a str>,
    pub provider: &'a str,
    pub secret: &'a str,
    pub routing_mode: RoutingMode,
    pub direct_rules: &'a [String],
}

impl<'a> RenderParams<'a> {
    #[cfg(test)]
    pub fn test_default(subscription: Option<&'a str>, provider: &'a str, secret: &'a str) -> Self {
        Self {
            mixed_port: crate::settings::DEFAULT_MIXED_PORT,
            controller_port: 19090,
            subscription,
            provider,
            secret,
            routing_mode: RoutingMode::Global,
            direct_rules: &[],
        }
    }
}

pub fn ensure_cn_rule_seeds(dir: &Path) -> io::Result<()> {
    let rules_dir = dir.join("rules");
    fs::create_dir_all(&rules_dir)?;
    let domain_seed = rules_dir.join("cn-domain.yaml");
    if !domain_seed.is_file() {
        fs::write(
            &domain_seed,
            "payload:\n  - '+.cn'\n  - '+.aliyun.com'\n  - '+.npmmirror.com'\n  - '+.baidu.com'\n  - '+.qq.com'\n",
        )?;
    }
    let ip_seed = rules_dir.join("cn-ip.yaml");
    if !ip_seed.is_file() {
        fs::write(
            &ip_seed,
            "payload:\n  - '223.5.5.0/24'\n  - '119.29.29.0/24'\n  - '114.114.114.0/24'\n",
        )?;
    }
    Ok(())
}

pub fn render(params: &RenderParams<'_>) -> io::Result<String> {
    settings::validate_mixed_port(params.mixed_port)?;
    let (_, compiled_user_rules) = settings::clean_and_validate_direct_rules(params.direct_rules)?;

    let mut rules: Vec<String> = BUILTIN_LAN_RULES.iter().map(|&r| r.to_owned()).collect();
    rules.push(QUIC_REJECT_RULE.to_owned());
    rules.extend(compiled_user_rules);

    if params.subscription.is_some() {
        for domain in GEMINI_ROUTED_DOMAINS {
            rules.push(format!("DOMAIN-SUFFIX,{domain},{GEMINI_AUTO_GROUP}"));
        }
    }

    if params.routing_mode == RoutingMode::BypassCn {
        for suffix in BUILTIN_CN_SUFFIXES {
            rules.push(format!("DOMAIN-SUFFIX,{suffix},DIRECT"));
        }
        rules.push("RULE-SET,cn-domain,DIRECT".to_owned());
        rules.push("RULE-SET,cn-ip,DIRECT,no-resolve".to_owned());
    }
    rules.push("MATCH,Agent-Select".to_owned());

    let mut config = json!({
        "mixed-port": params.mixed_port,
        "allow-lan": false,
        "bind-address": "127.0.0.1",
        "mode": "rule",
        "find-process-mode": "always",
        "external-controller": format!("127.0.0.1:{}", params.controller_port),
        "secret": params.secret,
        "tun": { "enable": false },
        "profile": { "store-selected": true },
        // Recover hostnames from TLS SNI / HTTP Host when clients connect by raw IP
        // without relying on stateful Fake-IP mappings that break across core restarts.
        "sniffer": {
            "enable": true,
            "force-dns-mapping": false,
            "parse-pure-ip": true,
            "override-destination": true,
            "sniff": {
                "TLS": { "ports": [443, 8443] },
                "HTTP": { "ports": [80, "8080-8880"], "override-destination": true }
            },
            "skip-dst-address": PRIVATE_SKIP_CIDRS
        },
        "dns": {
            "enable": true,
            "ipv6": false,
            "default-nameserver": DEFAULT_NAMESERVERS,
            "nameserver": DIRECT_NAMESERVERS,
            "direct-nameserver": DIRECT_NAMESERVERS,
            "proxy-server-nameserver": DIRECT_NAMESERVERS
        },
        "rules": rules
    });

    if params.routing_mode == RoutingMode::BypassCn {
        let rule_proxy = if params.subscription.is_some() {
            "Agent-Select"
        } else {
            "DIRECT"
        };
        config["rule-providers"] = json!({
            "cn-domain": {
                "type": "http",
                "behavior": "domain",
                "format": "yaml",
                "path": "./rules/cn-domain.yaml",
                "url": CN_DOMAIN_RULES_URL,
                "proxy": rule_proxy,
                "interval": 86400
            },
            "cn-ip": {
                "type": "http",
                "behavior": "ipcidr",
                "format": "yaml",
                "path": "./rules/cn-ip.yaml",
                "url": CN_IP_RULES_URL,
                "proxy": rule_proxy,
                "interval": 86400
            }
        });
    }

    if let Some(url) = params.subscription {
        config["proxy-providers"] = json!({
            (params.provider): {
                "type": "http",
                "url": url,
                "proxy": "DIRECT",
                "interval": 3600,
                "health-check": { "enable": true, "url": HEALTH_URL, "interval": 300 }
            }
        });
        config["proxy-groups"] = json!([
            { "name": "Agent-Auto", "type": "url-test", "use": [params.provider], "url": HEALTH_URL,
              "interval": 300, "tolerance": 50, "empty-fallback": "REJECT" },
            { "name": GEMINI_AUTO_GROUP, "type": "url-test", "use": [params.provider], "url": GEMINI_HEALTH_URL,
              "expected-status": "200", "interval": 180, "timeout": 5000, "tolerance": 100,
              "lazy": false, "empty-fallback": "REJECT" },
            { "name": "Agent-Select", "type": "select", "proxies": ["Agent-Auto"], "use": [params.provider] }
        ]);
    } else {
        config["proxy-groups"] = json!([
            { "name": "Agent-Select", "type": "select", "proxies": ["REJECT"] }
        ]);
    }

    serde_yaml_ng::to_string(&config).map_err(io::Error::other)
}

pub fn read(dir: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(dir.join("config.yaml")) {
        Ok(yaml) => Ok(Some(yaml)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

pub fn subscription(yaml: Option<&str>) -> io::Result<Option<String>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "kebab-case")]
    struct Config {
        #[serde(default)]
        proxy_providers: BTreeMap<String, Jms>,
    }
    #[derive(Deserialize)]
    struct Jms {
        url: String,
    }

    let Some(yaml) = yaml else { return Ok(None) };
    let config: Config = serde_yaml_ng::from_str(yaml)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "无法读取保存的 mihomo 配置。"))?;
    Ok(config.proxy_providers.into_iter().find_map(|(name, jms)| {
        let is_generation = name.strip_prefix("jms-").is_some_and(|sequence| {
            !sequence.is_empty() && sequence.bytes().all(|byte| byte.is_ascii_digit())
        });
        (name == JMS_PROVIDER || is_generation).then_some(jms.url)
    }))
}

pub fn write(dir: &Path, yaml: &str) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let temporary = dir.join(format!("config-{}.tmp", std::process::id()));
    let result =
        fs::write(&temporary, yaml).and_then(|()| fs::rename(&temporary, dir.join("config.yaml")));
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn without_subscription_allows_complete_lan_wsl_tailscale_and_rejects_public() {
        let params = RenderParams::test_default(None, JMS_PROVIDER, "test-secret");
        let cfg: Value = serde_yaml_ng::from_str(&render(&params).unwrap()).unwrap();
        assert_eq!(cfg["mixed-port"], 10818);
        assert_eq!(cfg["external-controller"], "127.0.0.1:19090");
        assert_eq!(cfg["allow-lan"], false);
        assert_eq!(cfg["find-process-mode"], "always");
        assert_eq!(cfg["tun"]["enable"], false);
        assert!(cfg["dns"].get("enhanced-mode").is_none());
        assert_eq!(cfg["proxy-groups"][0]["proxies"], json!(["REJECT"]));

        let rules: Vec<String> = cfg["rules"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        assert!(rules.contains(&"IP-CIDR,172.16.0.0/12,DIRECT,no-resolve".to_owned()));
        assert!(rules.contains(&"IP-CIDR,100.64.0.0/10,DIRECT,no-resolve".to_owned()));
        assert!(rules.contains(&"IP-CIDR6,fc00::/7,DIRECT,no-resolve".to_owned()));
        assert!(rules.contains(&"DOMAIN-SUFFIX,local,DIRECT".to_owned()));
        assert!(rules.contains(&QUIC_REJECT_RULE.to_owned()));
        assert!(!rules.iter().any(|r| r.contains(GEMINI_AUTO_GROUP)));
        assert_eq!(rules.last().map(String::as_str), Some("MATCH,Agent-Select"));
    }

    #[test]
    fn subscription_adds_dedicated_gemini_auto_group_and_routing_rules() {
        let custom = vec!["gemini.google.com".to_owned()];
        let params = RenderParams {
            mixed_port: 10818,
            controller_port: 19090,
            subscription: Some("https://example.invalid/sub"),
            provider: "jms",
            secret: "sec",
            routing_mode: RoutingMode::Global,
            direct_rules: &custom,
        };
        let cfg: Value = serde_yaml_ng::from_str(&render(&params).unwrap()).unwrap();
        let groups = cfg["proxy-groups"].as_array().unwrap();
        let gemini_group = groups
            .iter()
            .find(|g| g["name"] == GEMINI_AUTO_GROUP)
            .expect("Gemini-Auto group should exist when subscription is configured");
        assert_eq!(gemini_group["type"], "url-test");
        assert_eq!(gemini_group["url"], GEMINI_HEALTH_URL);
        assert_eq!(gemini_group["expected-status"], "200");
        assert_eq!(gemini_group["lazy"], false);
        assert_eq!(gemini_group["use"], json!(["jms"]));

        let rules: Vec<&str> = cfg["rules"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        let user_direct_idx = rules
            .iter()
            .position(|&r| r == "DOMAIN-SUFFIX,gemini.google.com,DIRECT")
            .unwrap();
        let gemini_rule_idx = rules
            .iter()
            .position(|&r| r == "DOMAIN-SUFFIX,gemini.google.com,Gemini-Auto")
            .unwrap();
        let match_idx = rules
            .iter()
            .position(|&r| r == "MATCH,Agent-Select")
            .unwrap();
        assert!(user_direct_idx < gemini_rule_idx);
        assert!(gemini_rule_idx < match_idx);
        assert!(rules.contains(&"DOMAIN-SUFFIX,bard.google.com,Gemini-Auto"));
        assert!(rules.contains(&"DOMAIN-SUFFIX,robinfrontend-pa.googleapis.com,Gemini-Auto"));
    }

    #[test]
    fn bypass_cn_mode_adds_rule_providers_and_custom_whitelist_before_match() {
        let custom = vec!["gitlab.corp.example".to_owned(), "172.30.0.0/16".to_owned()];
        let params = RenderParams {
            mixed_port: 17890,
            controller_port: 29090,
            subscription: Some("https://example.invalid/sub"),
            provider: "jms-1",
            secret: "sec",
            routing_mode: RoutingMode::BypassCn,
            direct_rules: &custom,
        };
        let cfg: Value = serde_yaml_ng::from_str(&render(&params).unwrap()).unwrap();
        assert_eq!(cfg["mixed-port"], 17890);
        assert_eq!(cfg["external-controller"], "127.0.0.1:29090");
        assert_eq!(cfg["rule-providers"]["cn-domain"]["proxy"], "Agent-Select");
        assert_eq!(cfg["rule-providers"]["cn-ip"]["proxy"], "Agent-Select");

        let rules: Vec<&str> = cfg["rules"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert!(rules.contains(&"DOMAIN-SUFFIX,gitlab.corp.example,DIRECT"));
        assert!(rules.contains(&"IP-CIDR,172.30.0.0/16,DIRECT,no-resolve"));
        assert!(rules.contains(&"DOMAIN-SUFFIX,npmmirror.com,DIRECT"));
        assert!(rules.contains(&"RULE-SET,cn-domain,DIRECT"));
        assert!(rules.contains(&"RULE-SET,cn-ip,DIRECT,no-resolve"));
        assert_eq!(rules.last().copied(), Some("MATCH,Agent-Select"));
    }

    #[test]
    fn dns_omits_blocked_overseas_resolvers_for_direct_queries() {
        let params = RenderParams::test_default(None, JMS_PROVIDER, "test-secret");
        let cfg: Value = serde_yaml_ng::from_str(&render(&params).unwrap()).unwrap();
        let dns = &cfg["dns"];
        assert_eq!(dns["default-nameserver"], json!(DEFAULT_NAMESERVERS));
        assert_eq!(dns["nameserver"], json!(DIRECT_NAMESERVERS));
        assert_eq!(dns["direct-nameserver"], json!(DIRECT_NAMESERVERS));
        assert_eq!(dns["proxy-server-nameserver"], json!(DIRECT_NAMESERVERS));
    }

    #[test]
    fn reads_legacy_config_and_omits_credentials_from_parse_errors() {
        assert_eq!(subscription(None).unwrap(), None);
        assert_eq!(subscription(Some("secret: earlier-value\n")).unwrap(), None);
        let error = subscription(Some("proxy-providers: [private-url")).unwrap_err();
        assert!(!error.to_string().contains("private-url"));
    }
}
