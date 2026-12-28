use super::*;
use std::cell::Cell;

struct Model {
    current: Cell<u16>,
    host: Cell<u16>,
    boot: Cell<bool>,
    saved: Cell<u16>,
    fail: &'static str,
}

fn config(port: u16, boot: bool) -> AppSettings {
    AppSettings {
        mixed_port: port,
        auto_start_on_boot: boot,
        ..Default::default()
    }
}

fn status(port: u16, running: bool) -> CoreStatus {
    CoreStatus {
        running,
        desired_running: running,
        stopping: false,
        starting: false,
        pid: running.then_some(1),
        mixed_port: port,
        controller_port: 9000,
        watchdog_error: None,
    }
}

impl Model {
    fn new(fail: &'static str) -> Self {
        Self {
            current: Cell::new(8080),
            host: Cell::new(8080),
            boot: Cell::new(false),
            saved: Cell::new(8080),
            fail,
        }
    }
    fn check(&self, stage: &str) -> io::Result<()> {
        if self.fail.contains(stage) {
            return Err(io::Error::other(stage.to_owned()));
        }
        Ok(())
    }
}

impl Backend for Model {
    fn host_port(&self) -> io::Result<Option<u16>> {
        Ok(Some(self.host.get()))
    }
    fn autostart_enabled(&self) -> bool {
        self.boot.get()
    }
    fn apply(&self, cfg: &AppSettings, run: bool) -> io::Result<CoreStatus> {
        self.current.set(if run { cfg.mixed_port } else { 0 });
        self.check(if cfg.mixed_port == 8080 {
            "restore"
        } else {
            "apply"
        })?;
        Ok(status(cfg.mixed_port, run))
    }
    fn host(&self, port: u16) -> io::Result<()> {
        self.host.set(port);
        if port != 8080 {
            self.check("host")?;
        }
        Ok(())
    }
    fn autostart(&self, value: bool) -> io::Result<()> {
        self.boot.set(value);
        if value {
            self.check("boot")?;
        }
        Ok(())
    }
    fn commit(&self, cfg: &AppSettings) -> io::Result<()> {
        self.check("commit")?;
        self.saved.set(cfg.mixed_port);
        Ok(())
    }
}

fn running(port: u16, custom: bool) -> AgentStatus {
    AgentStatus {
        id: port.to_string(),
        pid: 1,
        instance_id: 1,
        launch_port: port,
        launch_mode: "browser",
        proxy_override: custom,
        active_connections: 0,
        total_connections: 0,
    }
}

#[test]
fn busy_port_then_retry_retains_instance_history() {
    let busy = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let b = busy.local_addr().unwrap().port();
    let model = Model::new("apply restore");
    let attempt = |m: &Model| {
        switch(
            m,
            &status(8080, true),
            &config(8080, false),
            &config(b, true),
        )
    };
    let error = attempt(&model).err().unwrap();
    assert_ne!(error.code, "recoveryRequired");
    assert_eq!(
        (
            model.saved.get(),
            model.current.get(),
            model.host.get(),
            model.boot.get()
        ),
        (8080, 8080, 8080, false)
    );
    drop(busy);
    let model = Model::new("");
    assert_eq!(attempt(&model).unwrap().mixed_port, b);
    assert_eq!(
        (
            model.saved.get(),
            model.current.get(),
            model.host.get(),
            model.boot.get()
        ),
        (b, b, b, true)
    );
    let instances = || vec![running(8080, false), running(b, false), running(8080, true)];
    assert_eq!(affected(instances(), b).len(), 1);
    assert_eq!(affected(instances(), 8100).len(), 2);
}

#[test]
fn failed_stage_restores_only_changed_state_and_reports_failed_recovery() {
    for stage in ["apply", "host", "boot", "commit", "commit restore"] {
        let m = Model::new(stage);
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let error = switch(
            &m,
            &status(8080, true),
            &config(8080, false),
            &config(port, true),
        )
        .err()
        .unwrap();
        assert_eq!(error.code == "recoveryRequired", stage.contains("restore"));
        assert_eq!(
            (m.saved.get(), m.current.get(), m.host.get(), m.boot.get()),
            (8080, 8080, 8080, false)
        );
    }
}

#[test]
fn stopped_core_stays_offline_and_stale_edits_are_rejected() {
    let m = Model::new("");
    let old = config(8080, false);
    let next = config(8081, false);
    assert!(
        !switch(&m, &status(8080, false), &old, &next)
            .unwrap()
            .running
    );
    assert_eq!(
        (m.saved.get(), m.current.get(), m.host.get()),
        (8081, 0, 8080)
    );
    let patch = SettingsPatch {
        expected_revision: 2,
        mixed_port: 8082,
        routing_mode: old.routing_mode.clone(),
        direct_rules: vec![],
        auto_start_on_boot: false,
        auto_start_core: false,
        auto_check_updates: true,
    };
    assert_eq!(
        candidate(&old, patch).err().unwrap().kind(),
        io::ErrorKind::WouldBlock
    );
}

#[test]
#[ignore = "requires bundled Windows sidecars, runs a private mihomo with no subscription"]
fn isolated_mihomo_port_switch() {
    use crate::adapters::mihomo::process::verify_local_socks5_handshake as handshake;
    crate::ensure_rustls_crypto_provider();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    std::fs::write(dir.join("agents.json"), b"[]").unwrap();
    crate::application::bootstrap::prepare(dir).unwrap();
    let bind = || TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let a = bind().local_addr().unwrap().port();
    let initial = config(a, false);
    settings::save(dir, &initial).unwrap();
    let core = CoreManager::default();
    let agents = AgentsManager::default();
    let started = core.start(dir, || {}).unwrap();
    handshake(a).unwrap();
    let backend = Desktop {
        dir,
        core: &core,
        agents: &agents,
        notify: Arc::new(|| {}),
    };
    let occupied = bind();
    let b = occupied.local_addr().unwrap().port();
    let target = config(b, false);
    assert!(switch(&backend, &started, &initial, &target).is_err());
    assert_eq!(settings::load(dir).unwrap().mixed_port, a);
    assert_eq!(core.status().unwrap().pid, started.pid);
    handshake(a).unwrap();
    drop(occupied);
    let next = switch(&backend, &started, &initial, &target).unwrap();
    assert_eq!(next.mixed_port, b);
    handshake(b).unwrap();
    let c = bind().local_addr().unwrap().port();
    switch(&backend, &next, &target, &config(c, false)).unwrap();
    handshake(c).unwrap();
    core.stop().unwrap();
    assert!(!core.status().unwrap().running);
    crate::application::bootstrap::prepare(dir).unwrap();
    assert_eq!(settings::load(dir).unwrap().mixed_port, c);
}
