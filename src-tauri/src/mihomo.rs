use crate::config_gen::{CONTROLLER_PORT, HEALTH_URL, JMS_PROVIDER};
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
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Nodes {
    selected: String,
    auto_available: bool,
    proxies: Vec<Node>,
}

#[derive(Deserialize, Serialize)]
struct Node {
    name: String,
    #[serde(rename = "type")]
    kind: String,
}

impl Controller {
    pub fn new(secret: String) -> io::Result<Self> {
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
        })
    }

    pub fn secret(&self) -> &str {
        &self.secret
    }

    pub fn with_provider(&self, provider: String) -> Self {
        Self {
            client: self.client.clone(),
            secret: self.secret.clone(),
            provider,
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
        struct Selector {
            now: String,
            all: Vec<String>,
        }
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
                    "读取 JMS 节点",
                )?,
                "读取 JMS 节点",
            )?;
            provider.proxies.unwrap_or_default()
        } else {
            Vec::new()
        };
        Ok(Nodes {
            selected: selector.now,
            auto_available,
            proxies,
        })
    }

    pub fn update_provider(&self) -> io::Result<()> {
        send(
            self.request(Method::PUT, &self.provider_path())
                .timeout(Duration::from_secs(45)),
            "更新 JMS 订阅",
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
            .query(&[
                ("url", HEALTH_URL),
                ("timeout", "5000"),
                ("expected", "204"),
            ])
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

    fn request(&self, method: Method, path: &[&str]) -> RequestBuilder {
        self.client
            .request(method, endpoint(path))
            .bearer_auth(&self.secret)
    }

    fn provider_path(&self) -> [&str; 3] {
        ["providers", "proxies", &self.provider]
    }
}

fn endpoint(path: &[&str]) -> Url {
    let mut url =
        Url::parse(&format!("http://127.0.0.1:{CONTROLLER_PORT}")).expect("valid controller URL");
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
        let url = endpoint(&["providers", "proxies", "jms", "香港/100%?#", "healthcheck"]);
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        assert_eq!(
            url.path(),
            "/providers/proxies/jms/%E9%A6%99%E6%B8%AF%2F100%25%3F%23/healthcheck"
        );
        assert!(url.query().is_none());
    }
}
