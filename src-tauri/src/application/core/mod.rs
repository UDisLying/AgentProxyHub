use crate::{
    adapters::mihomo::config_gen::{self, RenderParams, JMS_PROVIDER},
    adapters::mihomo::{process::*, Controller},
    adapters::storage::settings::{self, AppSettings, DEFAULT_MIXED_PORT},
    adapters::windows::job::JobProcess,
};
use serde::Serialize;
use std::{
    io,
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
    stopping: bool,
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
            stopping: false,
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
    pub desired_running: bool,
    pub stopping: bool,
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
        let guard = self
            .state
            .lock()
            .map_err(|e| io::Error::other(e.to_string()))?;
        // The watcher owns the running slot. A status poll must not consume its exit.
        let alive = match guard.running.as_ref() {
            Some(running) if !running.process.wait(Duration::ZERO)? => Some(running),
            _ => None,
        };
        let (running, pid, mixed_port, controller_port) = match alive {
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
            stopping: guard.stopping,
            desired_running: guard.desired_running,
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
                        desired_running: true,
                        stopping: false,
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
                    guard.watchdog_error = Some(err.to_string());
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
        self.spawn_configured(data_dir, &settings::load(data_dir)?, on_state_change)
    }

    fn spawn_configured(
        &self,
        data_dir: &Path,
        app_settings: &AppSettings,
        on_state_change: Arc<dyn Fn() + Send + Sync>,
    ) -> io::Result<CoreStatus> {
        let binary = resolve_mihomo()?;
        let mixed_port = app_settings.mixed_port;
        let runtime = crate::adapters::storage::paths::runtime(data_dir);

        if app_settings.routing_mode == settings::RoutingMode::BypassCn {
            config_gen::ensure_cn_rule_seeds(&runtime)?;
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
            config_gen::write(&runtime, &yaml)?;

            let process = JobProcess::spawn(&binary, &runtime)?;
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
                guard.desired_running = true;
                guard.watchdog_error = None;
                guard.cached_mixed_port = mixed_port;
                guard.cached_controller_port = controller_port;
                guard.generation.store(0, Ordering::Relaxed);
                guard.starting = false;
                guard.running = Some(running_arc.clone());
            }

            self.spawn_watchdog(running_arc, data_dir.to_path_buf(), on_state_change.clone());
            on_state_change();

            return Ok(CoreStatus {
                running: true,
                desired_running: true,
                stopping: false,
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

                let Ok(_change)=crate::application::config::lock() else {return;};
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
                        guard.desired_running = false;
                    }
                    on_state_change();
                }
            });
    }

    pub fn stop(&self) -> io::Result<()> {
        let _op = self
            .op_lock
            .lock()
            .map_err(|e| io::Error::other(e.to_string()))?;
        let running = {
            let mut state = self
                .state
                .lock()
                .map_err(|e| io::Error::other(e.to_string()))?;
            state.desired_running = false;
            state.crash_count = 0;
            state.watchdog_error = None;
            state.stopping = true;
            state.running.clone()
        };
        // Keep the tracked handle visible until the process really exits.
        let result = (|| -> io::Result<()> {
            if let Some(core) = running {
                if !core.process.wait(Duration::ZERO)? {
                    core.process.stop()?;
                }
            }
            Ok(())
        })();
        let mut state = self
            .state
            .lock()
            .map_err(|e| io::Error::other(e.to_string()))?;
        state.stopping = false;
        match &result {
            Ok(()) => state.running = None,
            Err(err) => state.watchdog_error = Some(err.to_string()),
        }
        result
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
    ) -> io::Result<crate::adapters::mihomo::Nodes> {
        let _change = crate::application::config::lock()?;
        let controller = self.controller()?;
        let mut cfg = settings::load(dir)?;
        controller.select(name)?;
        let previous = cfg.selected_node.replace(name.to_owned());
        if let Err(e) = settings::save(dir, &cfg) {
            controller.restore_selection(previous.as_deref());
            return Err(e);
        }
        controller.list()
    }

    pub fn save_subscription(&self, dir: &Path, url: &str) -> io::Result<()> {
        let url = settings::validate_subscription(url)?.to_owned();
        let _change = crate::application::config::lock()?;
        let _op = self
            .op_lock
            .lock()
            .map_err(|err| io::Error::other(err.to_string()))?;

        let previous_settings = settings::load(dir)?;
        let mut next_settings = previous_settings.clone();
        next_settings.subscription_url = Some(url);
        if let Err(err) = self
            .reload_or_write_locked(dir, &next_settings, true)
            .and_then(|_| settings::save(dir, &next_settings))
        {
            if let Err(restore) = self.reload_or_write_locked(dir, &previous_settings, true) {
                return Err(io::Error::other(format!("{err}。恢复订阅失败：{restore}")));
            }
            return Err(err);
        }
        Ok(())
    }

    /// Use the candidate in memory. The coordinator publishes it on disk only after success.
    pub fn apply_settings(
        &self,
        dir: &Path,
        next: &AppSettings,
        should_run: bool,
        notify: Arc<dyn Fn() + Send + Sync>,
    ) -> io::Result<CoreStatus> {
        let _op = self
            .op_lock
            .lock()
            .map_err(|e| io::Error::other(e.to_string()))?;
        let current = self
            .state
            .lock()
            .map_err(|e| io::Error::other(e.to_string()))?
            .running
            .clone();
        if !should_run {
            if current.is_some() {
                return Err(io::Error::other("内核状态正在变化，请稍后重试。"));
            }
            self.reload_or_write_locked(dir, next, false)?;
            self.state
                .lock()
                .map_err(|e| io::Error::other(e.to_string()))?
                .cached_mixed_port = next.mixed_port;
            return self.status();
        }
        if let Some(core) = current {
            if core.mixed_port == next.mixed_port && !core.process.wait(Duration::ZERO)? {
                self.reload_or_write_locked(dir, next, false)?;
                return self.status();
            }
            // Detach the watcher first so intentional stops do not schedule a restart.
            self.state
                .lock()
                .map_err(|e| io::Error::other(e.to_string()))?
                .running = None;
            if let Err(e) = core.process.stop() {
                if !core.process.wait(Duration::ZERO)? {
                    self.state
                        .lock()
                        .map_err(|e| io::Error::other(e.to_string()))?
                        .running = Some(core.clone());
                    self.spawn_watchdog(core, dir.to_path_buf(), notify.clone());
                    return Err(e);
                }
            }
        }
        self.state
            .lock()
            .map_err(|e| io::Error::other(e.to_string()))?
            .starting = true;
        let _starting = StartingGuard { state: &self.state };
        self.spawn_configured(dir, next, notify).inspect_err(|err| {
            if let Ok(mut state) = self.state.lock() {
                state.desired_running = false;
                state.watchdog_error = Some(err.to_string());
            }
        })
    }

    fn reload_or_write_locked(
        &self,
        dir: &Path,
        cfg: &AppSettings,
        bump_provider_generation: bool,
    ) -> io::Result<()> {
        let runtime = crate::adapters::storage::paths::runtime(dir);
        let dir = runtime.as_path();
        if cfg.routing_mode == settings::RoutingMode::BypassCn {
            config_gen::ensure_cn_rule_seeds(dir)?;
        }

        let running_opt = {
            let guard = self
                .state
                .lock()
                .map_err(|err| io::Error::other(err.to_string()))?;
            if let Some(core) = &guard.running {
                if core.process.wait(Duration::ZERO)? {
                    return Err(io::Error::other("内核已退出，等待看门狗处理后重试。"));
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

        if let Some(ref _g_node) = gemini_node {
            if let Some(g_ms) = gemini_delay_ms {
                message.push_str(&format!("；Gemini 探测成功（{g_ms} ms）。"));
            } else {
                message.push_str(
                    "；但当前节点探测 Gemini 超时，建议切回 Agent-Auto 或切换 Gemini 可达节点。",
                );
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

    #[test]
    #[ignore = "starts only private Windows jobs from the bundled mihomo binary"]
    fn isolated_watchdog_restarts_then_stops_at_limit() {
        crate::ensure_rustls_crypto_provider();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("agents.json"), "[]").unwrap();
        crate::application::bootstrap::prepare(root).unwrap();
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        crate::application::config::update(root, |s| s.mixed_port = port).unwrap();
        let core = CoreManager::default();
        core.start(root, || {}).unwrap();
        for attempt in 0..=MAX_WATCHDOG_CRASHES {
            let watched = core.state.lock().unwrap().running.clone().unwrap();
            watched.process.terminate().unwrap();
            let deadline = Instant::now() + Duration::from_secs(18);
            loop {
                let status = core.status().unwrap();
                if attempt == MAX_WATCHDOG_CRASHES && !status.desired_running {
                    assert!(!status.running && status.watchdog_error.is_some());
                    break;
                }
                if status.running && status.pid != Some(watched.process.id()) {
                    assert!(attempt < MAX_WATCHDOG_CRASHES);
                    verify_local_socks5_handshake(port).unwrap();
                    break;
                }
                assert!(Instant::now() < deadline, "watchdog transition timed out");
                thread::sleep(Duration::from_millis(50));
            }
        }
        core.stop().unwrap();
    }
}
