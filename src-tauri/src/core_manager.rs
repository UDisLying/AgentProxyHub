use crate::{
    config_gen::{self, CONTROLLER_PORT, JMS_PROVIDER, MIXED_PORT},
    mihomo::Controller,
    windows_job::JobProcess,
};
use serde::Serialize;
use std::{
    env, io,
    io::{BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct CoreManager {
    running: Option<RunningCore>,
}

struct RunningCore {
    process: JobProcess,
    controller: Controller,
    subscription: Option<String>,
    generation: u64,
}

impl RunningCore {
    fn prepare_reload(&mut self, url: Option<&str>) -> io::Result<(Controller, String)> {
        // Loading a provider in mihomo v1.19.34 closes connections carrying its name.
        // Each reload uses an unused name so established connections can finish on the old provider.
        self.generation += 1;
        let provider = format!("{JMS_PROVIDER}-{}", self.generation);
        let yaml = config_gen::render(url, &provider, self.controller.secret())?;
        Ok((self.controller.with_provider(provider), yaml))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreStatus {
    running: bool,
    pid: Option<u32>,
    mixed_port: u16,
    controller_port: u16,
}

impl CoreManager {
    pub fn status(&mut self) -> io::Result<CoreStatus> {
        if let Some(running) = &self.running {
            if running.process.wait(Duration::ZERO)? {
                self.running = None;
            }
        }
        Ok(CoreStatus {
            running: self.running.is_some(),
            pid: self.running.as_ref().map(|core| core.process.id()),
            mixed_port: MIXED_PORT,
            controller_port: CONTROLLER_PORT,
        })
    }

    pub fn start(&mut self, data_dir: &Path) -> io::Result<CoreStatus> {
        let status = self.status()?;
        if status.running {
            return Ok(status);
        }

        let binary = resolve_mihomo()?;
        let ports = [MIXED_PORT, CONTROLLER_PORT]
            .map(|port| {
                TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|err| {
                    io::Error::new(err.kind(), format!("端口 {port} 无法绑定：{err}"))
                })
            })
            .into_iter()
            .collect::<io::Result<Vec<_>>>()?;
        let existing = config_gen::read(data_dir)?;
        let subscription = config_gen::subscription(existing.as_deref())?;
        let controller = Controller::new(fresh_secret()?)?;
        let yaml = config_gen::render(subscription.as_deref(), JMS_PROVIDER, controller.secret())?;
        config_gen::write(data_dir, &yaml)?;

        drop(ports);
        let process = JobProcess::spawn(&binary, data_dir)?;
        let seconds = if subscription.is_some() { 45 } else { 10 };
        let deadline = Instant::now() + Duration::from_secs(seconds);
        loop {
            if process.wait(Duration::ZERO)? {
                return Err(io::Error::other(format!(
                    "mihomo 启动时退出（退出码 {}）。可用 mihomo -t 检查生成的配置。",
                    process.exit_code()?
                )));
            }
            if controller_ready(controller.secret())
                && TcpStream::connect_timeout(
                    &SocketAddr::from((Ipv4Addr::LOCALHOST, MIXED_PORT)),
                    Duration::from_millis(200),
                )
                .is_ok()
            {
                self.running = Some(RunningCore {
                    process,
                    controller,
                    subscription,
                    generation: 0,
                });
                return self.status();
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("mihomo 未在 {seconds} 秒内开放两个本地端口。"),
                ));
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn stop(&mut self) -> io::Result<()> {
        let Some(running) = &self.running else {
            return Ok(());
        };
        if !running.process.wait(Duration::ZERO)? {
            running.process.stop()?;
        }
        self.running = None;
        Ok(())
    }

    pub fn controller(&mut self) -> io::Result<Controller> {
        self.status()?;
        self.running
            .as_ref()
            .map(|core| core.controller.clone())
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "请先启动 mihomo。"))
    }

    pub fn save_subscription(&mut self, dir: &Path, url: &str) -> io::Result<()> {
        let url = validate_subscription(url)?;
        self.status()?;
        if let Some(running) = &mut self.running {
            let (controller, new_yaml) = running.prepare_reload(Some(url))?;
            config_gen::write(dir, &new_yaml)?;
            if let Err(err) = controller.reload(&new_yaml) {
                let previous_url = running.subscription.clone();
                let (previous_controller, previous_yaml) =
                    running.prepare_reload(previous_url.as_deref())?;
                config_gen::write(dir, &previous_yaml).map_err(|restore| {
                    io::Error::other(format!("{err} 恢复原配置文件失败：{restore}"))
                })?;
                // A timed-out request may have already reached mihomo.
                return match previous_controller.reload(&previous_yaml) {
                    Ok(()) => {
                        running.controller = previous_controller;
                        Err(io::Error::other(format!("{err} 已恢复原订阅。")))
                    }
                    Err(restore) => Err(io::Error::other(format!(
                        "{err} 原配置文件已恢复。{restore}"
                    ))),
                };
            }
            running.controller = controller;
            running.subscription = Some(url.to_owned());
        } else {
            let yaml = config_gen::render(Some(url), JMS_PROVIDER, &fresh_secret()?)?;
            config_gen::write(dir, &yaml)?;
        }
        Ok(())
    }
}

fn validate_subscription(input: &str) -> io::Result<&str> {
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

fn fresh_secret() -> io::Result<String> {
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|err| io::Error::other(err.to_string()))?;
    Ok(secret.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn resolve_mihomo() -> io::Result<PathBuf> {
    let installed = env::current_exe()?.with_file_name("mihomo.exe");
    if installed.is_file() {
        return Ok(installed);
    }
    #[cfg(debug_assertions)]
    {
        let development = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("binaries")
            .join(format!("mihomo-{}.exe", env!("APP_TARGET")));
        if development.is_file() {
            return Ok(development);
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "找不到 mihomo，请将 sidecar 放到 {} 或 {}。",
                development.display(),
                installed.display()
            ),
        ))
    }
    #[cfg(not(debug_assertions))]
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!("找不到 mihomo，请将 sidecar 放到 {}。", installed.display()),
    ))
}

fn controller_ready(secret: &str) -> bool {
    let timeout = Duration::from_millis(200);
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, CONTROLLER_PORT));
    let probe = || -> io::Result<bool> {
        let mut stream = TcpStream::connect_timeout(&address, timeout)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        write!(stream, "GET /version HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {secret}\r\nConnection: close\r\n\r\n")?;
        let mut reader = BufReader::new(stream);
        Ok(reader.fill_buf()?.starts_with(b"HTTP/1.1 200 "))
    };
    probe().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::validate_subscription;

    #[test]
    fn validates_subscriptions_without_rewriting_the_query() {
        let url = "https://example.invalid/sub?token=A%2Fb+c&format=mihomo";
        assert_eq!(validate_subscription(&format!(" {url} ")).unwrap(), url);
        for invalid in [
            "file:///tmp/nodes",
            "https:missing-authority",
            "https://user:pass@host/path",
            "https://host/with space",
        ] {
            assert!(validate_subscription(invalid).is_err());
        }
    }
}
