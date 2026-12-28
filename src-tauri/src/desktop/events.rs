use crate::{application::agents::AgentStatus, application::core::CoreManager, desktop::tray};
use tauri::{AppHandle, Emitter, Manager};

pub(crate) fn make_core_change_notifier(app: AppHandle) -> impl Fn() + Send + Sync + 'static {
    move || {
        if let Ok(status) = app.state::<CoreManager>().status() {
            let _ = app.emit("core-changed", status);
        }
    }
}

pub(crate) fn agent_changed(app: &AppHandle, started: bool, status: AgentStatus) {
    if started {
        let _ = app.emit("agent-started", status);
    } else {
        let _ = app.emit("agent-exited", status);
    }
    tray::refresh(app);
}

pub fn refresh_tray(app: &AppHandle) {
    tray::refresh(app);
}

pub fn update_state(app: &AppHandle, state: crate::application::updates::UpdateState) {
    let _ = app.emit("update-state-changed", state);
}
