use crate::{
    adapters::windows::icons as app_icon,
    adapters::windows::uwp as uwp_helper,
    application::agents::{self, AgentConfig, AgentStatus, AgentsManager, RunningAgentSummary},
    application::core::CoreManager,
    application::monitor::Monitor,
    application::{
        self,
        agents::launch::{Confirmations, LaunchError},
    },
    check_running, data_dir,
    desktop::events::agent_changed,
    desktop::events::make_core_change_notifier,
    desktop::tray,
};
use std::io;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
pub(crate) async fn get_agents(app: AppHandle) -> Result<Vec<AgentConfig>, String> {
    let dir = data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || agents::read(&dir))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn save_agent(app: AppHandle, agent: AgentConfig) -> Result<(), String> {
    let dir = data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || agents::save(&dir, agent))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())?;
    tray::refresh(&app);
    Ok(())
}

#[tauri::command]
pub(crate) async fn delete_agent(app: AppHandle, id: String) -> Result<(), String> {
    let dir = data_dir(&app)?;
    let agents_mgr = app.state::<AgentsManager>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || agents_mgr.remove(&dir, &id))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())?;
    tray::refresh(&app);
    Ok(())
}

#[tauri::command]
pub(crate) async fn get_running_agents(app: AppHandle) -> Result<Vec<AgentStatus>, String> {
    let agents_mgr = app.state::<AgentsManager>().inner().clone();
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let monitor = app_clone.state::<Monitor>();
        agents_mgr.statuses(Some(monitor.inner()))
    })
    .await
    .map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn get_running_agent_summaries(
    app: AppHandle,
) -> Result<Vec<RunningAgentSummary>, String> {
    let dir = data_dir(&app)?;
    let agents_mgr = app.state::<AgentsManager>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || agents_mgr.running_summaries(&dir))
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn get_agent_icons(
    app: AppHandle,
    requests: Vec<app_icon::AgentIconRequest>,
) -> Result<std::collections::HashMap<String, String>, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        app_clone
            .state::<app_icon::IconCache>()
            .resolve_batch(requests)
    })
    .await
    .map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn pick_agent_exe(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("选择 Agent 可执行文件")
            .add_filter("Windows 可执行文件", &["exe"])
            .blocking_pick_file()
            .map(|path| {
                path.into_path()
                    .map(|p| p.to_string_lossy().into_owned())
                    .map_err(|err| err.to_string())
            })
            .transpose()
    })
    .await
    .map_err(|err| err.to_string())?
}

pub(crate) async fn launch_agent_inner(
    app: AppHandle,
    id: String,
    takeover: Option<(u64, bool)>,
) -> Result<AgentStatus, LaunchError> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = data_dir(&app).map_err(io::Error::other)?;
        let event_app = app.clone();
        let launcher = application::agents::launch::Launcher {
            manager: &app.state::<AgentsManager>(),
            core: &app.state::<CoreManager>(),
            confirmations: &app.state::<Confirmations>(),
            lifecycle: &app.state::<crate::application::lifecycle::Shutdown>(),
        };
        launcher.run(
            &dir,
            id,
            takeover,
            make_core_change_notifier(app.clone()),
            move |started, status| agent_changed(&event_app, started, status),
        )
    })
    .await
    .map_err(|e| io::Error::other(e.to_string()))?
}

#[tauri::command]
pub(crate) async fn launch_agent(app: AppHandle, id: String) -> Result<AgentStatus, LaunchError> {
    launch_agent_inner(app, id, None).await
}

#[tauri::command]
pub(crate) async fn relaunch_agent_takeover(
    app: AppHandle,
    id: String,
    conflict_id: u64,
    force: bool,
) -> Result<AgentStatus, LaunchError> {
    launch_agent_inner(app, id, Some((conflict_id, force))).await
}

#[tauri::command]
pub(crate) async fn kill_agent(app: AppHandle, pid: u32, instance_id: u64) -> Result<(), String> {
    let agents_mgr = app.state::<AgentsManager>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _change = application::config::lock()?;
        check_running(&app)?;
        agents_mgr.stop_instance(pid, instance_id)
    })
    .await
    .map_err(|err| err.to_string())?
    .map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn fix_uwp_loopback(package_name: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || uwp_helper::fix_loopback(package_name.trim()))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn detect_agents(
    app: AppHandle,
) -> Result<Vec<application::agents::import::Candidate>, String> {
    let dir = data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || application::agents::import::scan(&dir))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) async fn import_agents(
    app: AppHandle,
    selected: Vec<application::agents::import::Candidate>,
) -> Result<(), String> {
    let dir = data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        application::agents::import::import(&dir, selected)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    tray::refresh(&app);
    Ok(())
}

#[tauri::command]
pub(crate) fn browser_executables() -> Vec<&'static str> {
    use aph_rules::agents::catalog::{Behavior, CLIENTS};
    CLIENTS
        .iter()
        .filter(|c| c.behavior == Behavior::Browser)
        .flat_map(|c| c.executables.iter().copied())
        .collect()
}

#[tauri::command]
pub(crate) async fn list_uwp_apps() -> Result<Vec<uwp_helper::InstalledUwpApp>, String> {
    tauri::async_runtime::spawn_blocking(uwp_helper::list_installed_packages)
        .await
        .map_err(|err| err.to_string())
}
