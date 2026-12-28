use crate::{
    application::agents::AgentsManager, application::core::CoreManager,
    application::monitor::Monitor, application::updates::UpdateManager,
};
use serde::Deserialize;
use std::{
    io,
    sync::atomic::{AtomicU8, Ordering},
};
use tauri::{AppHandle, Manager};

const RUNNING: u8 = 0;
const STOPPING: u8 = 1;
const STOPPED: u8 = 2;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShutdownMode {
    GracefulCloseAll,
    ProxyOnly,
}

#[derive(Default)]
pub struct Shutdown(AtomicU8);

impl Shutdown {
    pub fn ensure_running(&self) -> io::Result<()> {
        if self.started() {
            return Err(io::Error::other("AgentProxyHub 正在退出。"));
        }
        Ok(())
    }

    pub fn started(&self) -> bool {
        self.0.load(Ordering::Acquire) != RUNNING
    }

    pub fn finished(&self) -> bool {
        self.0.load(Ordering::Acquire) == STOPPED
    }
}

impl Shutdown {
    fn begin(&self) -> io::Result<()> {
        self.0
            .compare_exchange(RUNNING, STOPPING, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|_| io::Error::other("应用正在退出或更新中。"))
    }

    fn failed(&self) {
        self.0.store(RUNNING, Ordering::Release);
    }

    pub fn complete(&self) {
        self.0.store(STOPPED, Ordering::Release);
    }
}

fn drain(app: &AppHandle, mode: ShutdownMode) -> io::Result<()> {
    let _change = super::config::lock()?;
    app.state::<Monitor>().stop_all();
    let agents = app.state::<AgentsManager>();
    let clients = match mode {
        ShutdownMode::GracefulCloseAll => agents.stop_all_agents_gracefully(),
        ShutdownMode::ProxyOnly => Ok(()),
    };
    let host = agents.stop_host();
    let core = app.state::<CoreManager>().stop();
    clients.and(host).and(core)
}

pub fn execute_shutdown(app: AppHandle, mode: ShutdownMode) {
    if app.state::<Shutdown>().begin().is_err() {
        return;
    }
    tauri::async_runtime::spawn_blocking(move || {
        // Normal quits are best effort. Skip scheduled installs if any service failed to stop.
        if drain(&app, mode).is_ok() {
            app.state::<UpdateManager>()
                .launch_install_on_exit_if_scheduled(&app);
        }
        app.state::<Shutdown>().complete();
        app.exit(0);
    });
}

pub fn shutdown_for_update(app: &AppHandle, mode: ShutdownMode) -> io::Result<()> {
    let state = app.state::<Shutdown>();
    state.begin()?;
    drain(app, mode).inspect_err(|_| state.failed())
}

pub fn restore_running_after_update_failure(app: &AppHandle) {
    app.state::<Shutdown>().failed();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_one_shutdown_can_start_and_failed_handoff_reopens_gate() {
        let state = Shutdown::default();
        assert!(!state.started());
        state.begin().unwrap();
        assert!(state.started() && !state.finished());
        assert!(state.begin().is_err());
        state.failed();
        state.begin().unwrap();
        state.complete();
        assert!(state.finished());
        assert!(state.begin().is_err());
    }
}
