use crate::{application::lifecycle, application::updates as updater};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};

#[tauri::command]
pub(crate) async fn get_update_state(app: AppHandle) -> Result<updater::UpdateState, String> {
    Ok(app.state::<updater::UpdateManager>().snapshot(&app))
}

#[tauri::command]
pub(crate) async fn check_for_updates(
    app: AppHandle,
    manual: bool,
) -> Result<updater::UpdateState, String> {
    let mgr = app.state::<updater::UpdateManager>().inner().clone();
    mgr.check(&app, manual).await
}

#[tauri::command]
pub(crate) async fn download_update(
    app: AppHandle,
    events: Channel<updater::UpdateProgressEvent>,
) -> Result<updater::UpdateState, String> {
    let mgr = app.state::<updater::UpdateManager>().inner().clone();
    mgr.download(&app, events).await
}

#[tauri::command]
pub(crate) async fn install_downloaded_update(
    app: AppHandle,
    mode: lifecycle::ShutdownMode,
) -> Result<(), String> {
    let mgr = app.state::<updater::UpdateManager>().inner().clone();
    mgr.install(&app, mode).await
}

#[tauri::command]
pub(crate) async fn set_install_on_exit(
    app: AppHandle,
    enabled: bool,
) -> Result<updater::UpdateState, String> {
    app.state::<updater::UpdateManager>()
        .set_install_on_exit(&app, enabled)
}

#[tauri::command]
pub(crate) async fn skip_update_version(
    app: AppHandle,
    version: String,
) -> Result<updater::UpdateState, String> {
    app.state::<updater::UpdateManager>()
        .skip_version(&app, version)
}

#[tauri::command]
pub(crate) fn open_release_page(url: String) -> Result<(), String> {
    crate::adapters::updates::staging::open_release_page(&url)
}
