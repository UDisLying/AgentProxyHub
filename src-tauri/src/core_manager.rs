use crate::{
    config_gen::{self, RenderParams, JMS_PROVIDER},
    mihomo::Controller,
    settings::{self, AppSettings, DEFAULT_MIXED_PORT},
    windows_job::JobProcess,
};
use serde::Serialize;
use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

const MAX_WATCHDOG_CRASHES: u32 = 3;

#[derive(Clone, Default)]
pub struct CoreManager {
    op_lock: Arc<Mutex<()>>,
    state: Arc<Mutex<CoreState>>,
}

struct CoreState {
    running: Option<Arc<RunningCore>>,
    desired_running: bool,
    starting: bool,
    crash_count: u32,
    watchdog_error: Option<String>,
    cached_mixed_port: u16,
    cached_controller_port: u16,
    generation: AtomicU64,
}

impl Default for CoreState {
    fn default() -> Self {
        Self {
            running: None,
            desired_running: false,
            starting: false,
            crash_count: 0,
            watchdog_error: None,
            cached_mixed_port: DEFAULT_MIXED_PORT,
            cached_controller_port: 0,
            generation: AtomicU64::new(0),
        }
    }
}

struct RunningCore {
    process: JobProcess,
    controller: Mutex<Controller>,
    mixed_port: u16,
    controller_port: u16,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreStatus {
    pub running: bool,
    pub starting: bool,
    pub pid: Option<u32>,
    pub mixed_port: u16,
    pub controller_port: u16,
    pub watchdog_error: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxySelfTestResult {
    pub mixed_port: u16,
    pub local_port_ok: bool,
    pub active_node: String,
    pub delay_ms: Option<u16>,
    pub gemini_node: Option<String>,
    pub gemini_delay_ms: Option<u16>,
    pub message: String,
}

struct StartingGuard<'a> {
    state: &'a Mutex<CoreState>,
}

impl Drop for StartingGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.starting = false;
        }
    }
}

impl CoreManager {
    pub fn sync_cached_port(&self, data_dir: &Path) {
        if let Ok(cfg) = settings::load(data_dir) {
            if let Ok(mut guard) = self.state.lock() {
                if guard.running.is_none() {
                    guard.cached_mixed_port = cfg.mixed_port;
                }
            }
        }
    }

    /// Fast, non-blocking status read (<1 ms) — never blocks behind long start/reload I/O.
    pub fn status(&self) -> io::Result<CoreStatus> {
        let mut guard = self
            .state
            .lock()
            .map_err(|err| io::Error::other(err.to_string()))?;
        if let Some(running) = &guard.running {
            if running.process.wait(Duration::ZERO)? {
                guard.running = None;
            }
        }
        let (running, pid, mixed_port, controller_port) = match &guard.running {
            Some(core) => (
                true,
                Some(core.process.id()),
                core.mixed_port,
                core.controller_port,
            ),
            None => (
                false,
                None,
                guard.cached_mixed_port,
                guard.cached_controller_port,
            ),
        };
        Ok(CoreStatus {
            running,
            starting: guard.starting,
            pid,
            mixed_port,
            controller_port,
            watchdog_error: guard.watchdog_error.clone(),
        })
    }

    pub fn start<F>(&self, data_dir: &Path, on_state_change: F) -> io::Result<CoreStatus>
    where
        F: Fn() + Send + Sync + 'static,
    {
        let _op = self
            .op_lock
            .lock()
            .map_err(|err| io::Error::other(err.to_string()))?;
        {
            let mut guard = self
                .state
                .lock()
                .map_err(|err| io::Error::other(err.to_string()))?;
            if let Some(running) = guard.running.clone() {
                if !running.process.wait(Duration::ZERO)? {
                    guard.desired_running = true;
                    return Ok(CoreStatus {
                        running: true,
                        starting: false,
                        pid: Some(running.process.id()),
                        mixed_port: running.mixed_port,
                        controller_port: running.controller_port,
                        watchdog_error: guard.watchdog_error.clone(),
                    });
                }
                guard.running = None;
            }
            guard.desired_running = true;
            guard.crash_count = 0;
            guard.watchdog_error = None;
            guard.starting = true;
        }
        let _starting = StartingGuard { state: &self.state };
        on_state_change();

        match self.spawn_core_instance(data_dir, Arc::new(on_state_change)) {
            Ok(status) => Ok(status),
            Err(err) => {
                if let Ok(mut guard) = self.state.lock() {
                    guard.desired_running = false;
                }
                Err(err)
            }
        }
    }

    fn spawn_core_instance(
        &self,
        data_dir: &Path,
        on_state_change: Arc<dyn Fn() + Send + Sync>,
    ) -> io::Result<CoreStatus> {
        let binary = resolve_mihomo()?;
        let app_settings = settings::load(data_dir)?;
        let mixed_port = app_settings.mixed_port;

        if app_settings.routing_mode == settings::RoutingMode::BypassCn {
            config_gen::ensure_cn_rule_seeds(data_dir)?;
        }

        // Check mixed_port availability upfront with an actionable message.
        let mixed_probe = TcpListener::bind((Ipv4Addr::LOCALHOST, mixed_port)).map_err(|err| {
            io::Error::new(
                err.kind(),
                format!(
                    "混合代理端口 {mixed_port} 无法绑定（可能已被其他代理程序占用）：{err}。可在「内核」页修改混合端口。"
                ),
            )
        })?;
        drop(mixed_probe);

        let mut last_err = None;
        for attempt in 0..2 {
            let controller_port = allocate_free_controller_port(mixed_port)?;
            let controller = Controller::new(fresh_secret()?, controller_port)?;
            let yaml = config_gen::render(&RenderParams {
                mixed_port,
                controller_port,
                subscription: app_settings.subscription_url.as_deref(),
                provider: JMS_PROVIDER,
                secret: controller.secret(),
                routing_mode: app_settings.routing_mode,
                direct_rules: &app_settings.direct_rules,
            })?;
            config_gen::write(data_dir, &yaml)?;

            let process = JobProcess::spawn(&binary, data_dir)?;
            let seconds = if app_settings.subscription_url.is_some() {
                45
            } else {
                10
            };
            let deadline = Instant::now() + Duration::from_secs(seconds);
            let mut started_ok = false;

            loop {
                if process.wait(Duration::ZERO)? {
                    let code = process.exit_code()?;
                    last_err = Some(io::Error::other(format!(
                        "mihomo 启动时退出（退出码 {code}）。请检查端口 {mixed_port} 是否被抢占或配置是否有效。"
                    )));
                    break;
                }
                if controller_ready(controller_port, controller.secret())
                    && TcpStream::connect_timeout(
                        &SocketAddr::from((Ipv4Addr::LOCALHOST, mixed_port)),
                        Duration::from_millis(200),
                    )
                    .is_ok()
                {
                    started_ok = true;
                    break;
                }
                if Instant::now() >= deadline {
                    let _ = process.stop();
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!("mihomo 未在 {seconds} 秒内就绪（混合端口 {mixed_port} / 控制端口 {controller_port}）。"),
                    ));
                }
                thread::sleep(Duration::from_millis(100));
            }

            if !started_ok {
                if attempt == 0 {
                    continue;
                }
                return Err(last_err.unwrap_or_else(|| io::Error::other("mihomo 启动失败。")));
            }

            controller.restore_selection(app_settings.selected_node.as_deref());

            let running_arc = Arc::new(RunningCore {
                process,
                controller: Mutex::new(controller),
                mixed_port,
                controller_port,
            });
            let pid = running_arc.process.id();

            {
                let mut guard = self
                    .state
                    .lock()
                    .map_err(|err| io::Error::other(err.to_string()))?;
                guard.cached_mixed_port = mixed_port;
                guard.cached_controller_port = controller_port;
                guard.generation.store(0, Ordering::Relaxed);
                guard.starting = false;
                guard.running = Some(running_arc.clone());
            }

            self.spawn_watchdog(
                running_arc,
                data_dir.to_path_buf(),
                on_state_change.clone(),
            );
            on_state_change();

            return Ok(CoreStatus {
                running: true,
                starting: false,
                pid: Some(pid),
                mixed_port,
                controller_port,
                watchdog_error: None,
            });
        }

        Err(last_err.unwrap_or_else(|| io::Error::other("mihomo 启动失败。")))
    }

    fn spawn_watchdog(
        &self,
        watched: Arc<RunningCore>,
        data_dir: PathBuf,
        on_state_change: Arc<dyn Fn() + Send + Sync>,
    ) {
        let manager = self.clone();
        let pid = watched.process.id();
        let _ = thread::Builder::new()
            .name(format!("mihomo-watchdog-{pid}"))
            .spawn(move || {
                let _ = watched.process.wait_infinite();

                let backoff_secs = {
                    let Ok(mut guard) = manager.state.lock() else {
                        return;
                    };
                    let is_current = guard
                        .running
                        .as_ref()
                        .is_some_and(|cur| Arc::ptr_eq(cur, &watched));
                    if !is_current {
                        return;
                    }
                    guard.running = None;
                    if !guard.desired_running {
                        guard.crash_count = 0;
                        drop(guard);
                        on_state_change();
                        return;
                    }
                    guard.crash_count += 1;
                    if guard.crash_count > MAX_WATCHDOG_CRASHES {
                        guard.desired_running = false;
                        guard.watchdog_error = Some(
                            "mihomo 内核连续异常退出超过 3 次，看门狗已停止自动重启，请检查端口或订阅配置。"
                                .to_owned(),
                        );
                        drop(guard);
                        on_state_change();
                        return;
                    }
                    1u64 << (guard.crash_count - 1).min(2)
                };

                on_state_change();
                thread::sleep(Duration::from_secs(backoff_secs));

                let Ok(_op) = manager.op_lock.lock() else {
                    return;
                };
                {
                    let Ok(mut guard) = manager.state.lock() else {
                        return;
                    };
                    if !guard.desired_running || guard.running.is_some() {
                        return;
                    }
                    guard.starting = true;
                }
                let _starting = StartingGuard {
                    state: &manager.state,
                };
                on_state_change();

                if let Err(err) = manager.spawn_core_instance(&data_dir, on_state_change.clone()) {
                    if let Ok(mut guard) = manager.state.lock() {
                        guard.watchdog_error =
                            Some(format!("内核异常退出后自动重启失败：{err}"));
                        if guard.crash_count >= MAX_WATCHDOG_CRASHES {
                            guard.desired_running = false;
                        }
                    }
                    on_state_change();
                }
            });
    }

    pub fn stop(&self) -> io::Result<()> {
        {
            let mut guard = self
                .state
                .lock()
                .map_err(|err| io::Error::other(err.to_string()))?;
            guard.desired_running = false;
            guard.crash_count = 0;
            guard.watchdog_error = None;
        }
        let _op = self
            .op_lock
            .lock()
            .map_err(|err| io::Error::other(err.to_string()))?;
        let running = {
            let mut guard = self
                .state
                .lock()
                .map_err(|err| io::Error::other(err.to_string()))?;
            guard.running.take()
        };
        if let Some(core) = running {
            if !core.process.wait(Duration::ZERO)? {
                core.process.stop()?;
            }
        }
        Ok(())
    }

    pub fn controller(&self) -> io::Result<Controller> {
        let guard = self
            .state
            .lock()
            .map_err(|err| io::Error::other(err.to_string()))?;
        let Some(core) = &guard.running else {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "请先启动 mihomo 内核。",
            ));
        };
        if core.process.wait(Duration::ZERO)? {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "mihomo 内核已停止。",
            ));
        }
        let ctrl = core
            .controller
            .lock()
            .map_err(|err| io::Error::other(err.to_string()))?
            .clone();
        Ok(ctrl)
    }

    pub fn select_and_persist_node(
        &self,
        dir: &Path,
        name: &str,
    ) -> io::Result<crate::mihomo::Nodes> {
        let controller = self.controller()?;
        controller.select(name)?;
        let mut cfg = settings::load(dir)?;
        cfg.selected_node = Some(name.to_owned());
        settings::save(dir, &cfg)?;
        controller.list()
    }

    pub fn save_subscription(&self, dir: &Path, url: &str) -> io::Result<()> {
        let url = settings::validate_subscription(url)?.to_owned();
        let _op = self
            .op_lock
            .lock()
            .map_err(|err| io::Error::other(err.to_string()))?;

        let previous_settings = settings::load(dir)?;
        let mut next_settings = previous_settings.clone();
        next_settings.subscription_url = Some(url);
        settings::save(dir, &next_settings)?;

        if let Err(err) = self.reload_or_write_locked(dir, &next_settings, true) {
            let _ = settings::save(dir, &previous_settings);
            let _ = self.reload_or_write_locked(dir, &previous_settings, true);
            return Err(err);
        }
        Ok(())
    }

    /// Applies updated `AppSettings` (routing rules or mixed_port).
    /// If `mixed_port` changed while running, restarts mihomo on the new port; otherwise hot-reloads in-place.
    pub fn apply_settings<F>(
        &self,
        dir: &Path,
        previous: &AppSettings,
        next: &AppSettings,
        on_state_change: F,
    ) -> io::Result<CoreStatus>
    where
        F: Fn() + Send + Sync + 'static,
    {
        let _op = self
            .op_lock
            .lock()
            .map_err(|err| io::Error::other(err.to_string()))?;

        {
            if let Ok(mut guard) = self.state.lock() {
                if guard.running.is_none() {
                    guard.cached_mixed_port = next.mixed_port;
                }
            }
        }

        let running_core = {
            let mut guard = self
                .state
                .lock()
                .map_err(|err| io::Error::other(err.to_string()))?;
            if let Some(core) = &guard.running {
                if core.process.wait(Duration::ZERO)? {
                    guard.running = None;
                }
            }
            guard.running.clone()
        };

        let Some(core) = running_core else {
            self.reload_or_write_locked(dir, next, false)?;
            return self.status();
        };

        if core.mixed_port != next.mixed_port {
            // Check new port availability BEFORE stopping existing running core!
            let probe =
                TcpListener::bind((Ipv4Addr::LOCALHOST, next.mixed_port)).map_err(|err| {
                    io::Error::new(
                        err.kind(),
                        format!("新混合端口 {} 已被占用，无法切换：{err}", next.mixed_port),
                    )
                })?;
            drop(probe);

            {
                let mut guard = self
                    .state
                    .lock()
                    .map_err(|err| io::Error::other(err.to_string()))?;
                guard.running = None;
                guard.starting = true;
            }
            let _starting = StartingGuard { state: &self.state };
            if !core.process.wait(Duration::ZERO)? {
                let _ = core.process.stop();
            }
            let callback = Arc::new(on_state_change);
            return match self.spawn_core_instance(dir, callback.clone()) {
                Ok(status) => Ok(status),
                Err(err) => {
                    let _ = settings::save(dir, previous);
                    let _ = self.spawn_core_instance(dir, callback);
                    Err(err)
                }
            };
        }

        if let Err(err) = self.reload_or_write_locked(dir, next, false) {
            let _ = settings::save(dir, previous);
            let _ = self.reload_or_write_locked(dir, previous, false);
            return Err(err);
        }
        self.status()
    }

    fn reload_or_write_locked(
        &self,
        dir: &Path,
        cfg: &AppSettings,
        bump_provider_generation: bool,
    ) -> io::Result<()> {
        if cfg.routing_mode == settings::RoutingMode::BypassCn {
            config_gen::ensure_cn_rule_seeds(dir)?;
        }

        let running_opt = {
            let mut guard = self
                .state
                .lock()
                .map_err(|err| io::Error::other(err.to_string()))?;
            if let Some(core) = &guard.running {
                if core.process.wait(Duration::ZERO)? {
                    guard.running = None;
                }
            }
            let gen = if bump_provider_generation && guard.running.is_some() {
                guard.generation.fetch_add(1, Ordering::Relaxed) + 1
            } else {
                guard.generation.load(Ordering::Relaxed)
            };
            guard.running.clone().map(|c| (c, gen))
        };

        if let Some((core, gen)) = running_opt {
            let provider = if gen == 0 {
                JMS_PROVIDER.to_owned()
            } else {
                format!("{JMS_PROVIDER}-{gen}")
            };
            let current_ctrl = core
                .controller
                .lock()
                .map_err(|err| io::Error::other(err.to_string()))?
                .clone();
            let next_ctrl = current_ctrl.with_provider(provider.clone());
            let yaml = config_gen::render(&RenderParams {
                mixed_port: core.mixed_port,
                controller_port: core.controller_port,
                subscription: cfg.subscription_url.as_deref(),
                provider: &provider,
                secret: next_ctrl.secret(),
                routing_mode: cfg.routing_mode,
                direct_rules: &cfg.direct_rules,
            })?;
            config_gen::write(dir, &yaml)?;
            next_ctrl.reload(&yaml)?;
            next_ctrl.restore_selection(cfg.selected_node.as_deref());
            if let Ok(mut slot) = core.controller.lock() {
                *slot = next_ctrl;
            }
        } else {
            let yaml = config_gen::render(&RenderParams {
                mixed_port: cfg.mixed_port,
                controller_port: 19090,
                subscription: cfg.subscription_url.as_deref(),
                provider: JMS_PROVIDER,
                secret: &fresh_secret()?,
                routing_mode: cfg.routing_mode,
                direct_rules: &cfg.direct_rules,
            })?;
            config_gen::write(dir, &yaml)?;
        }
        Ok(())
    }

    pub fn test_proxy_chain(&self) -> io::Result<ProxySelfTestResult> {
        let status = self.status()?;
        if !status.running {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "请先启动 mihomo 内核后再执行链路自检。",
            ));
        }
        let mixed_port = status.mixed_port;
        let local_port_ok = verify_local_socks5_handshake(mixed_port).is_ok();
        if !local_port_ok {
            return Ok(ProxySelfTestResult {
                mixed_port,
                local_port_ok: false,
                active_node: "未知".to_owned(),
                delay_ms: None,
                gemini_node: None,
                gemini_delay_ms: None,
                message: format!("本地混合端口 127.0.0.1:{mixed_port} SOCKS5 握手失败。"),
            });
        }

        let controller = self.controller()?;
        let (active_node, delay_ms) = controller.active_chain_delay()?;
        let (gemini_node, gemini_delay_ms) = if active_node == "REJECT" {
            (None, None)
        } else {
            match controller.gemini_chain_delay() {
                Ok(Some((node, ms))) => (Some(node), ms),
                _ => (None, None),
            }
        };

        let mut message = if active_node == "REJECT" {
            format!(
                "本地端口 127.0.0.1:{mixed_port} 正常响应，但尚未配置有效订阅（当前出站为 REJECT）。"
            )
        } else if let Some(ms) = delay_ms {
            format!("链路畅通：127.0.0.1:{mixed_port} → {active_node} → 通用探测成功（{ms} ms）")
        } else {
            format!(
                "本地端口 127.0.0.1:{mixed_port} 正常，但当前节点「{active_node}」访问外网探测超时或不可达，请尝试切换节点或更新订阅"
            )
        };

        if let Some(ref g_node) = gemini_node {
            if let Some(g_ms) = gemini_delay_ms {
                message.push_str(&format!("；Gemini 专属优选 → {g_node}（{g_ms} ms）。"));
            } else {
                message.push_str(&format!(
                    "；Gemini 专属优选（{g_node}）探测超时，请检查订阅节点对 Gemini 的可达性。"
                ));
            }
        } else if !message.ends_with('。') {
            message.push('。');
        }

        Ok(ProxySelfTestResult {
            mixed_port,
            local_port_ok,
            active_node,
            delay_ms,
            gemini_node,
            gemini_delay_ms,
            message,
        })
    }
}

fn verify_local_socks5_handshake(mixed_port: u16) -> io::Result<()> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, mixed_port));
    let timeout = Duration::from_secs(2);
    let mut stream = TcpStream::connect_timeout(&addr, timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    stream.write_all(&[0x05, 0x01, 0x00])?;
    let mut reply = [0u8; 2];
    stream.read_exact(&mut reply)?;
    if reply == [0x05, 0x00] {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "SOCKS5 握手响应异常。",
        ))
    }
}

fn allocate_free_controller_port(avoid_port: u16) -> io::Result<u16> {
    for _ in 0..8 {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        if port != avoid_port && port != 9090 {
            return Ok(port);
        }
    }
    Err(io::Error::other("无法分配空闲的本地控制端口。"))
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

fn controller_ready(controller_port: u16, secret: &str) -> bool {
    let timeout = Duration::from_millis(200);
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, controller_port));
    let probe = || -> io::Result<bool> {
        let mut stream = TcpStream::connect_timeout(&address, timeout)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        write!(
            stream,
            "GET /version HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {secret}\r\nConnection: close\r\n\r\n"
        )?;
        let mut reader = BufReader::new(stream);
        Ok(reader.fill_buf()?.starts_with(b"HTTP/1.1 200 "))
    };
    probe().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_ephemeral_controller_port_avoiding_9090_and_mixed_port() {
        let port = allocate_free_controller_port(10818).unwrap();
        assert!(port >= 1024);
        assert_ne!(port, 9090);
        assert_ne!(port, 10818);
    }

    #[test]
    fn validates_subscriptions_without_rewriting_the_query() {
        let url = "https://example.invalid/sub?token=A%2Fb+c&format=mihomo";
        assert_eq!(
            settings::validate_subscription(&format!(" {url} ")).unwrap(),
            url
        );
        for invalid in [
            "file:///tmp/nodes",
            "https:missing-authority",
            "https://user:pass@host/path",
            "https://host/with space",
        ] {
            assert!(settings::validate_subscription(invalid).is_err());
        }
    }
}
