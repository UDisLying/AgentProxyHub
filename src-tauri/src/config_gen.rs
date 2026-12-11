use serde::Deserialize;
use serde_json::json;
use std::{collections::BTreeMap, fs, io, path::Path};

pub const MIXED_PORT: u16 = 10818;
pub const CONTROLLER_PORT: u16 = 9090;
pub const JMS_PROVIDER: &str = "jms";
pub const HEALTH_URL: &str = "https://www.gstatic.com/generate_204";
const DEFAULT_NAMESERVERS: &[&str] = &["223.5.5.5", "119.29.29.29", "1.1.1.1", "8.8.8.8"];
const DIRECT_NAMESERVERS: &[&str] = &[
    "https://223.5.5.5/dns-query",
    "https://1.12.12.12/dns-query",
    "system",
];
const NAMESERVERS: &[&str] = &[
    "https://223.5.5.5/dns-query",
    "https://1.12.12.12/dns-query",
    "https://1.1.1.1/dns-query",
    "https://8.8.8.8/dns-query",
    "system",
];

pub fn render(subscription: Option<&str>, provider: &str, secret: &str) -> io::Result<String> {
    let mut config = json!({
        "mixed-port": MIXED_PORT,
        "allow-lan": false,
        "bind-address": "127.0.0.1",
        "mode": "rule",
        "external-controller": format!("127.0.0.1:{CONTROLLER_PORT}"),
        "secret": secret,
        "tun": { "enable": false },
        "profile": { "store-selected": true },
        // Some Chromium network services resolve locally before the SOCKS hook sees
        // the connection. Recover the hostname from TLS for public IP-only requests.
        "sniffer": {
            "enable": true,
            "force-dns-mapping": false,
            "parse-pure-ip": true,
            "override-destination": true,
            "sniff": { "TLS": { "ports": [443] } },
            "skip-dst-address": [
                "127.0.0.0/8", "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16",
                "169.254.0.0/16", "::1/128", "fc00::/7", "fe80::/10"
            ]
        },
        "dns": {
            "enable": true,
            "enhanced-mode": "fake-ip",
            "default-nameserver": DEFAULT_NAMESERVERS,
            "nameserver": NAMESERVERS,
            "direct-nameserver": DIRECT_NAMESERVERS,
            "proxy-server-nameserver": DIRECT_NAMESERVERS
        },
        "rules": [
            "IP-CIDR,127.0.0.0/8,DIRECT,no-resolve",
            "IP-CIDR,192.168.0.0/16,DIRECT,no-resolve",
            "IP-CIDR,10.0.0.0/8,DIRECT,no-resolve",
            "MATCH,Agent-Select"
        ]
    });

    if let Some(url) = subscription {
        config["proxy-providers"] = json!({
            (provider): {
                "type": "http",
                "url": url,
                "proxy": "DIRECT",
                "interval": 3600,
                "health-check": { "enable": true, "url": HEALTH_URL, "interval": 300 }
            }
        });
        config["proxy-groups"] = json!([
            { "name": "Agent-Auto", "type": "url-test", "use": [provider], "url": HEALTH_URL,
              "interval": 300, "tolerance": 50, "empty-fallback": "REJECT" },
            { "name": "Agent-Select", "type": "select", "proxies": ["Agent-Auto"], "use": [provider] }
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
    fn without_subscription_only_local_routes_are_allowed() {
        let cfg: Value =
            serde_yaml_ng::from_str(&render(None, JMS_PROVIDER, "test-secret").unwrap()).unwrap();
        assert_eq!(cfg["mixed-port"], 10818);
        assert_eq!(cfg["external-controller"], "127.0.0.1:9090");
        assert_eq!(cfg["allow-lan"], false);
        assert_eq!(cfg["tun"]["enable"], false);
        assert_eq!(cfg["proxy-groups"][0]["proxies"], json!(["REJECT"]));
        assert_eq!(cfg["rules"][3], "MATCH,Agent-Select");
    }

    #[test]
    fn provider_url_round_trips_as_yaml_data() {
        let url = "https://example.invalid/sub?token=example&name=a%20b#test";
        let yaml = render(Some(url), JMS_PROVIDER, "test-secret").unwrap();
        assert_eq!(subscription(Some(&yaml)).unwrap().as_deref(), Some(url));
        let cfg: Value = serde_yaml_ng::from_str(&yaml).unwrap();
        assert_eq!(cfg["proxy-providers"]["jms"]["url"], url);
        assert_eq!(cfg["proxy-providers"]["jms"]["proxy"], "DIRECT");
        assert!(cfg.get("proxies").is_none());
        assert_eq!(
            cfg["proxy-providers"]["jms"]["health-check"]["interval"],
            300
        );
        assert_eq!(cfg["proxy-groups"][0]["name"], "Agent-Auto");
        assert_eq!(cfg["proxy-groups"][1]["use"], json!(["jms"]));
    }

    #[test]
    fn reload_generation_uses_a_distinct_provider_without_losing_the_saved_url() {
        let url = "https://example.invalid/sub";
        let yaml = render(Some(url), "jms-3", "test-secret").unwrap();
        assert_eq!(subscription(Some(&yaml)).unwrap().as_deref(), Some(url));
        let cfg: Value = serde_yaml_ng::from_str(&yaml).unwrap();
        assert!(cfg["proxy-providers"].get(JMS_PROVIDER).is_none());
        assert_eq!(cfg["proxy-providers"]["jms-3"]["url"], url);
        assert_eq!(cfg["proxy-providers"]["jms-3"]["proxy"], "DIRECT");
        assert_eq!(cfg["proxy-groups"][0]["use"], json!(["jms-3"]));
        assert_eq!(cfg["proxy-groups"][1]["use"], json!(["jms-3"]));
    }

    #[test]
    fn dns_includes_direct_reachable_resolvers_for_subscription_updates() {
        let cfg: Value =
            serde_yaml_ng::from_str(&render(None, JMS_PROVIDER, "test-secret").unwrap()).unwrap();
        let dns = &cfg["dns"];
        assert_eq!(dns["default-nameserver"], json!(DEFAULT_NAMESERVERS));
        assert_eq!(dns["nameserver"], json!(NAMESERVERS));
        assert_eq!(dns["direct-nameserver"], json!(DIRECT_NAMESERVERS));
        assert_eq!(dns["proxy-server-nameserver"], json!(DIRECT_NAMESERVERS));
    }

    #[test]
    fn recovers_hostname_for_public_tls_connections_using_an_ip() {
        let cfg: Value =
            serde_yaml_ng::from_str(&render(None, JMS_PROVIDER, "test-secret").unwrap()).unwrap();
        let sniffer = &cfg["sniffer"];
        assert_eq!(sniffer["enable"], true);
        assert_eq!(sniffer["parse-pure-ip"], true);
        assert_eq!(sniffer["override-destination"], true);
        assert_eq!(sniffer["force-dns-mapping"], false);
        assert_eq!(sniffer["sniff"], json!({ "TLS": { "ports": [443] } }));
        assert!(sniffer["skip-dst-address"]
            .as_array()
            .unwrap()
            .contains(&json!("127.0.0.0/8")));
    }

    #[test]
    fn reads_phase_one_config_and_omits_credentials_from_parse_errors() {
        assert_eq!(subscription(None).unwrap(), None);
        assert_eq!(subscription(Some("secret: earlier-value\n")).unwrap(), None);
        let error = subscription(Some("proxy-providers: [private-url")).unwrap_err();
        assert!(!error.to_string().contains("private-url"));
    }
}
