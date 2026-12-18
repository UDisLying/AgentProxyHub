use crate::config_gen::{AUTO_GROUP, GEMINI_HEALTH_URL, HEALTH_URL, JMS_PROVIDER};
use reqwest::{
    blocking::{Client, RequestBuilder, Response},
    redirect::Policy,
    Method, StatusCode, Url,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::json;
use std::{io, time::Duration};

const SELECTOR: &[&str] = &["proxies", "Agent-Select"];

#[derive(Clone)]
pub struct Controller {
    client: Client,
    secret: String,
    provider: String,
    controller_port: u16,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Nodes {
    pub selected: String,
    pub auto_available: bool,
    pub gemini_auto_node: Option<String>,
    pub proxies: Vec<Node>,
}

#[derive(Deserialize, Serialize)]
pub struct Node {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Deserialize)]
struct Selector {
    now: String,
    all: Vec<String>,
}

impl Controller {
    pub fn new(secret: String, controller_port: u16) -> io::Result<Self> {
        // `tauri-plugin-updater` unifies `reqwest/rustls-no-provider` across the crate graph,
        // so ensure the process-level rustls CryptoProvider is installed before building a Client.
        crate::ensure_rustls_crypto_provider();
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|_| io::Error::other("无法创建 mihomo 控制接口客户端。"))?;
        Ok(Self {
            client,
            secret,
            provider: JMS_PROVIDER.into(),
            controller_port,
        })
    }

    pub fn secret(&self) -> &str {
        &self.secret
    }

    pub fn controller_port(&self) -> u16 {
        self.controller_port
    }

    pub fn with_provider(&self, provider: String) -> Self {
        Self {
            client: self.client.clone(),
            secret: self.secret.clone(),
            provider,
            controller_port: self.controller_port,
        }
    }

    pub fn reload(&self, yaml: &str) -> io::Result<()> {
        send(
            self.request(Method::PUT, &["configs"])
                .query(&[("force", "true")])
                .json(&json!({ "payload": yaml }))
                .timeout(Duration::from_secs(45)),
            "热重载配置",
        )?;
        Ok(())
    }

    pub fn list(&self) -> io::Result<Nodes> {
        #[derive(Deserialize)]
        struct Provider {
            proxies: Option<Vec<Node>>,
        }

        let selector: Selector = decode(
            send(self.request(Method::GET, SELECTOR), "读取代理组")?,
            "读取代理组",
        )?;
        let auto_available = selector.all.iter().any(|name| name == "Agent-Auto");
        let proxies = if auto_available {
            let provider: Provider = decode(
                send(
                    self.request(Method::GET, &self.provider_path()),
                    "读取订阅节点",
                )?,
                "读取订阅节点",
            )?;
            provider.proxies.unwrap_or_default()
        } else {
            Vec::new()
        };
        let gemini_auto_node = if auto_available {
            self.resolve_leaf_node(AUTO_GROUP)
        } else {
            None
        };
        Ok(Nodes {
            selected: selector.now,
            auto_available,
            gemini_auto_node,
            proxies,
        })
    }

    pub fn restore_selection(&self, preferred: Option<&str>) {
        let Ok(resp) = send(self.request(Method::GET, SELECTOR), "读取代理组") else {
            return;
        };
        let Ok(selector) = decode::<Selector>(resp, "读取代理组") else {
            return;
        };
        if let Some(target) = preferred.filter(|s| !s.is_empty()) {
            if selector.all.iter().any(|item| item == target) {
                if selector.now != target {
                    let _ = self.select(target);
                }
                return;
            }
        }
        if selector.now == "REJECT" && selector.all.iter().any(|item| item == "Agent-Auto") {
            let _ = self.select("Agent-Auto");
        }
    }

    pub fn update_provider(&self) -> io::Result<()> {
        send(
            self.request(Method::PUT, &self.provider_path())
                .timeout(Duration::from_secs(45)),
            "更新订阅",
        )?;
        Ok(())
    }

    pub fn select(&self, name: &str) -> io::Result<()> {
        send(
            self.request(Method::PUT, SELECTOR)
                .json(&json!({ "name": name })),
            "切换节点",
        )?;
        Ok(())
    }

    pub fn delay(&self, name: &str) -> io::Result<Option<u16>> {
        self.delay_for_url(name, HEALTH_URL, "204")
    }

    pub fn delay_gemini(&self, name: &str) -> io::Result<Option<u16>> {
        self.delay_for_url(name, GEMINI_HEALTH_URL, "200")
    }

    fn delay_for_url(&self, name: &str, url: &str, expected: &str) -> io::Result<Option<u16>> {
        #[derive(Deserialize)]
        struct Delay {
            delay: u16,
        }
        if matches!(name, "" | "." | "..") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "该节点名称无法用于测速。",
            ));
        }
        let [providers, proxies, provider] = self.provider_path();
        let response = self
            .request(
                Method::GET,
                &[providers, proxies, provider, name, "healthcheck"],
            )
            .query(&[("url", url), ("timeout", "5000"), ("expected", expected)])
            .timeout(Duration::from_secs(8))
            .send()
            .map_err(|err| request_error(&err, "测试节点延迟"))?;
        if matches!(
            response.status(),
            StatusCode::SERVICE_UNAVAILABLE | StatusCode::GATEWAY_TIMEOUT
        ) {
            return Ok(None);
        }
        let result: Delay = decode(check(response, "测试节点延迟")?, "测试节点延迟")?;
        Ok(Some(result.delay))
    }

    /// Probes the currently active unified `Agent-Select` chain against `GEMINI_HEALTH_URL`.
    pub fn gemini_chain_delay(&self) -> io::Result<Option<(String, Option<u16>)>> {
        #[derive(Deserialize)]
        struct Delay {
            delay: u16,
        }

        let Some(active_node) = self.resolve_leaf_node("Agent-Select") else {
            return Ok(None);
        };
        if active_node == "REJECT" {
            return Ok(None);
        }

        let response = self
            .request(Method::GET, &["proxies", "Agent-Select", "delay"])
            .query(&[
                ("url", GEMINI_HEALTH_URL),
                ("timeout", "5000"),
                ("expected", "200"),
            ])
            .timeout(Duration::from_secs(8))
            .send()
            .map_err(|err| request_error(&err, "Gemini 链路自检"))?;

        if matches!(
            response.status(),
            StatusCode::SERVICE_UNAVAILABLE
                | StatusCode::GATEWAY_TIMEOUT
                | StatusCode::BAD_GATEWAY
        ) {
            return Ok(Some((active_node, None)));
        }
        let result: Delay = decode(check(response, "Gemini 链路自检")?, "Gemini 链路自检")?;
        let current_node = self
            .resolve_leaf_node("Agent-Select")
            .unwrap_or(active_node);
        Ok(Some((current_node, Some(result.delay))))
    }

    fn resolve_leaf_node(&self, start_group: &str) -> Option<String> {
        let mut current = self.group_active_node(start_group)?;
        for _ in 0..4 {
            match self.group_active_node(&current) {
                Some(next) if next != current => current = next,
                _ => break,
            }
        }
        Some(current)
    }

    fn group_active_node(&self, group: &str) -> Option<String> {
        let resp = send(self.request(Method::GET, &["proxies", group]), "读取代理组").ok()?;
        let selector = decode::<Selector>(resp, "读取代理组").ok()?;
        (!selector.now.is_empty()).then_some(selector.now)
    }

    /// Probes the currently active `Agent-Select` outbound chain end-to-end.
    pub fn active_chain_delay(&self) -> io::Result<(String, Option<u16>)> {
        #[derive(Deserialize)]
        struct Delay {
            delay: u16,
        }

        let selector: Selector = decode(
            send(self.request(Method::GET, SELECTOR), "读取代理组")?,
            "读取代理组",
        )?;
        let active_label = if selector.now == AUTO_GROUP {
            if let Some(leaf) = self.resolve_leaf_node(AUTO_GROUP) {
                format!("{AUTO_GROUP} ({leaf})")
            } else {
                selector.now.clone()
            }
        } else {
            selector.now.clone()
        };

        if selector.now == "REJECT" {
            return Ok((active_label, None));
        }

        let response = self
            .request(Method::GET, &["proxies", "Agent-Select", "delay"])
            .query(&[
                ("url", HEALTH_URL),
                ("timeout", "5000"),
                ("expected", "204"),
            ])
            .timeout(Duration::from_secs(8))
            .send()
            .map_err(|err| request_error(&err, "代理链路自检"))?;

        if matches!(
            response.status(),
            StatusCode::SERVICE_UNAVAILABLE
                | StatusCode::GATEWAY_TIMEOUT
                | StatusCode::BAD_GATEWAY
        ) {
            return Ok((active_label, None));
        }
        let result: Delay = decode(check(response, "代理链路自检")?, "代理链路自检")?;
        Ok((active_label, Some(result.delay)))
    }

    fn request(&self, method: Method, path: &[&str]) -> RequestBuilder {
        self.client
            .request(method, endpoint(self.controller_port, path))
            .bearer_auth(&self.secret)
    }

    fn provider_path(&self) -> [&str; 3] {
        ["providers", "proxies", &self.provider]
    }
}

fn endpoint(controller_port: u16, path: &[&str]) -> Url {
    let mut url = Url::parse(&format!("http://127.0.0.1:{controller_port}"))
        .expect("valid controller URL");
    url.path_segments_mut()
        .expect("HTTP URL supports path segments")
        .extend(path);
    url
}

fn send(request: RequestBuilder, action: &str) -> io::Result<Response> {
    let response = request.send().map_err(|err| request_error(&err, action))?;
    check(response, action)
}

fn check(response: Response, action: &str) -> io::Result<Response> {
    if response.status().is_success() {
        return Ok(response);
    }
    // mihomo error bodies may include subscription URLs or credentials.
    Err(io::Error::other(format!(
        "{action}失败（mihomo HTTP {}）。",
        response.status().as_u16()
    )))
}

fn request_error(err: &reqwest::Error, action: &str) -> io::Error {
    if err.is_timeout() {
        io::Error::new(io::ErrorKind::TimedOut, format!("{action}超时。"))
    } else {
        io::Error::other(format!("{action}失败，无法连接 mihomo 控制接口。"))
    }
}

fn decode<T: DeserializeOwned>(response: Response, action: &str) -> io::Result<T> {
    response
        .json()
        .map_err(|_| io::Error::other(format!("{action}失败，mihomo 返回了无法识别的数据。")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_name_cannot_change_the_controller_endpoint() {
        let url = endpoint(
            29090,
            &["providers", "proxies", "jms", "香港/100%?#", "healthcheck"],
        );
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        assert_eq!(url.port(), Some(29090));
        assert_eq!(
            url.path(),
            "/providers/proxies/jms/%E9%A6%99%E6%B8%AF%2F100%25%3F%23/healthcheck"
        );
        assert!(url.query().is_none());
    }

    #[test]
    fn controller_constructs_without_panicking_when_rustls_no_provider_is_unified() {
        let controller = Controller::new("test-secret".into(), 29090)
            .expect("Controller::new should construct reqwest blocking client cleanly");
        assert_eq!(controller.controller_port(), 29090);
        assert_eq!(controller.secret(), "test-secret");
    }
}
