//! One operation owns the switch, including compensation. No disk write before readiness.
use crate::{
    adapters::storage::settings::{self, AppSettings, SettingsPatch, SettingsPublic},
    adapters::windows::autostart,
    application::agents::{AgentStatus, AgentsManager},
    application::core::{CoreManager, CoreStatus},
};
use serde::Serialize;
use std::{
    io,
    net::{Ipv4Addr, TcpListener},
    path::Path,
    sync::Arc,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSaveResult {
    settings: SettingsPublic,
    core_status: CoreStatus,
    requires_relaunch: Vec<AgentStatus>,
    port_changed_with_running_agents: usize,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SettingsError {
    code: &'static str,
    message: String,
    actual_port: Option<u16>,
}

impl From<io::Error> for SettingsError {
    fn from(e: io::Error) -> Self {
        Self {
            code: match e.kind() {
                io::ErrorKind::AddrInUse => "portInUse",
                io::ErrorKind::WouldBlock => "revisionConflict",
                _ => "settingsFailed",
            },
            message: e.to_string(),
            actual_port: None,
        }
    }
}

pub struct Desktop<'a> {
    pub dir: &'a Path,
    pub core: &'a CoreManager,
    pub agents: &'a AgentsManager,
    pub notify: Arc<dyn Fn() + Send + Sync>,
}

trait Backend {
    fn host_port(&self) -> io::Result<Option<u16>>;
    fn autostart_enabled(&self) -> bool;
    fn apply(&self, cfg: &AppSettings, run: bool) -> io::Result<CoreStatus>;
    fn host(&self, port: u16) -> io::Result<()>;
    fn autostart(&self, value: bool) -> io::Result<()>;
    fn commit(&self, cfg: &AppSettings) -> io::Result<()>;
}

impl Backend for Desktop<'_> {
    fn host_port(&self) -> io::Result<Option<u16>> {
        self.agents.host_port()
    }
    fn autostart_enabled(&self) -> bool {
        autostart::is_enabled()
    }
    fn apply(&self, cfg: &AppSettings, run: bool) -> io::Result<CoreStatus> {
        self.core
            .apply_settings(self.dir, cfg, run, self.notify.clone())
    }
    fn host(&self, port: u16) -> io::Result<()> {
        self.agents.reconfigure_port(self.dir, port)
    }
    fn autostart(&self, value: bool) -> io::Result<()> {
        autostart::set_enabled(value)
    }
    fn commit(&self, cfg: &AppSettings) -> io::Result<()> {
        settings::save(self.dir, cfg)
    }
}

fn switch(
    backend: &impl Backend,
    before: &CoreStatus,
    previous: &AppSettings,
    next: &AppSettings,
) -> Result<CoreStatus, SettingsError> {
    if before.starting || before.stopping || before.running != before.desired_running {
        return Err(io::Error::other("内核状态正在变化，请稍后重试。").into());
    }
    let port_changed = before.running && before.mixed_port != next.mixed_port;
    if port_changed {
        let probe = TcpListener::bind((Ipv4Addr::LOCALHOST, next.mixed_port)).map_err(|e| {
            io::Error::new(
                e.kind(),
                format!("新混合端口 {} 无法绑定：{e}", next.mixed_port),
            )
        })?;
        drop(probe);
    }
    let prior_host = backend.host_port()?;
    let prior_boot = backend.autostart_enabled();
    let mut touched_host = false;
    let mut touched_boot = false;
    let change = (|| -> io::Result<CoreStatus> {
        let status = backend.apply(next, before.running)?;
        if status.running != before.running || status.mixed_port != next.mixed_port {
            return Err(io::Error::other("内核状态已变化，请重试。"));
        }
        if before.running && prior_host.is_some_and(|port| port != next.mixed_port) {
            touched_host = true;
            backend.host(next.mixed_port)?;
        }
        if previous.auto_start_on_boot != next.auto_start_on_boot {
            touched_boot = true;
            backend.autostart(next.auto_start_on_boot)?;
            if backend.autostart_enabled() != next.auto_start_on_boot {
                return Err(io::Error::other("自启动设置未生效。"));
            }
        }
        backend.commit(next)?;
        Ok(status)
    })();
    match change {
        Ok(status) => Ok(status),
        Err(e) => {
            let mut failures = Vec::new();
            let mut restore = previous.clone();
            restore.mixed_port = before.mixed_port;
            match backend.apply(&restore, before.running) {
                Ok(s) if s.running == before.running && s.mixed_port == before.mixed_port => {}
                Ok(_) => failures.push("内核运行状态不匹配".to_owned()),
                Err(err) => failures.push(format!("内核：{err}")),
            }
            if touched_host {
                if let Some(old) = prior_host {
                    if let Err(err) = backend.host(old) {
                        failures.push(format!("代理宿主：{err}"));
                    } else if !matches!(backend.host_port(),Ok(Some(port)) if port==old) {
                        failures.push("共享宿主已停止，下次代理启动时重建".to_owned());
                    }
                }
            }
            if touched_boot {
                if let Err(err) = backend.autostart(prior_boot) {
                    failures.push(format!("自启动：{err}"));
                } else if backend.autostart_enabled() != prior_boot {
                    failures.push("自启动设置未恢复".into());
                }
            }
            if failures.is_empty() {
                return Err(e.into());
            }
            Err(SettingsError {
                code: "recoveryRequired",
                message: format!("{e}。部分状态未恢复，请检查并重试：{}", failures.join("、")),
                actual_port: None,
            })
        }
    }
}

fn candidate(previous: &AppSettings, patch: SettingsPatch) -> io::Result<AppSettings> {
    if patch.expected_revision != previous.revision {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "配置已变更，请重新加载设置后再保存。",
        ));
    }
    Ok(AppSettings {
        revision: previous
            .revision
            .checked_add(1)
            .ok_or_else(|| io::Error::other("设置版本异常"))?,
        mixed_port: settings::validate_mixed_port(patch.mixed_port)?,
        direct_rules: settings::clean_and_validate_direct_rules(&patch.direct_rules)?.0,
        routing_mode: patch.routing_mode,
        auto_start_on_boot: patch.auto_start_on_boot,
        auto_start_core: patch.auto_start_core,
        auto_check_updates: patch.auto_check_updates,
        ..previous.clone()
    })
}

fn affected(mut statuses: Vec<AgentStatus>, port: u16) -> Vec<AgentStatus> {
    statuses.retain(|s| s.launch_port != port && !s.proxy_override);
    statuses
}

pub fn save(
    backend: Desktop<'_>,
    patch: SettingsPatch,
) -> Result<SettingsSaveResult, SettingsError> {
    let previous = settings::load(backend.dir)?;
    let next = candidate(&previous, patch)?;
    let before = backend.core.status()?;
    let core_status = switch(&backend, &before, &previous, &next).map_err(|mut e| {
        e.actual_port = backend
            .core
            .status()
            .ok()
            .filter(|s| s.running)
            .map(|s| s.mixed_port);
        (backend.notify)();
        e
    })?;
    let requires_relaunch = affected(backend.agents.statuses(None), next.mixed_port);
    Ok(SettingsSaveResult {
        settings: next.to_public(),
        core_status,
        port_changed_with_running_agents: requires_relaunch.len(),
        requires_relaunch,
    })
}

#[cfg(test)]
mod tests;
