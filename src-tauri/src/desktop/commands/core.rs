use crate::{
    application,
    application::core::{CoreManager, CoreStatus, ProxySelfTestResult},
    application::monitor::Monitor,
    check_running, data_dir,
    desktop::events::make_core_change_notifier,
};
use tauri::Emitter;
use tauri::{AppHandle, Manager};

#[tauri::command]
pub(crate) async fn core_status(app: AppHandle) -> Result<CoreStatus, String> {
    app.state::<CoreManager>()
        .status()
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn core_start(app: AppHandle) -> Result<CoreStatus, String> {
    let dir = data_dir(&app)?;
    let lifecycle = app.clone();
    let core = app.state::<CoreManager>().inner().clone();
    let notifier = make_core_change_notifier(app);
    tauri::async_runtime::spawn_blocking(move || {
        let _change = application::config::lock()?;
        check_running(&lifecycle)?;
        core.start(&dir, notifier)
    })
    .await
    .map_err(|err| err.to_string())?
    .map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn core_stop(app: AppHandle) -> Result<(), String> {
    let core = app.state::<CoreManager>().inner().clone();
    let notify_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _change = application::config::lock()?;
        notify_app.state::<Monitor>().stop_all();
        let res = core.stop();
        if let Ok(status) = core.status() {
            let _ = notify_app.emit("core-changed", status);
        }
        res
    })
    .await
    .map_err(|err| err.to_string())?
    .map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn test_proxy_chain(app: AppHandle) -> Result<ProxySelfTestResult, String> {
    let core = app.state::<CoreManager>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.test_proxy_chain())
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}
