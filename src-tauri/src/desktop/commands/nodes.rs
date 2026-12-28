use crate::{
    adapters::mihomo::Nodes, adapters::storage::settings, application::core::CoreManager, data_dir,
};
use std::io;
use tauri::{AppHandle, Manager};

#[tauri::command]
pub(crate) async fn has_subscription(app: AppHandle) -> Result<bool, String> {
    let dir = data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        Ok::<bool, io::Error>(settings::load(&dir)?.subscription_url.is_some())
    })
    .await
    .map_err(|err| err.to_string())?
    .map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn save_subscription(app: AppHandle, url: String) -> Result<(), String> {
    let dir = data_dir(&app)?;
    let core = app.state::<CoreManager>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.save_subscription(&dir, &url))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn list_nodes(app: AppHandle) -> Result<Nodes, String> {
    let controller = app
        .state::<CoreManager>()
        .controller()
        .map_err(|err| err.to_string())?;
    tauri::async_runtime::spawn_blocking(move || controller.list())
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn update_jms(app: AppHandle) -> Result<Nodes, String> {
    let dir = data_dir(&app)?;
    let controller = app
        .state::<CoreManager>()
        .controller()
        .map_err(|err| err.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        controller.update_provider()?;
        if let Ok(cfg) = settings::load(&dir) {
            controller.restore_selection(cfg.selected_node.as_deref());
        }
        controller.list()
    })
    .await
    .map_err(|err| err.to_string())?
    .map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn select_node(app: AppHandle, name: String) -> Result<Nodes, String> {
    let dir = data_dir(&app)?;
    let core = app.state::<CoreManager>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.select_and_persist_node(&dir, &name))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn measure_node(app: AppHandle, name: String) -> Result<Option<u16>, String> {
    let controller = app
        .state::<CoreManager>()
        .controller()
        .map_err(|err| err.to_string())?;
    tauri::async_runtime::spawn_blocking(move || controller.delay(&name))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn measure_node_gemini(
    app: AppHandle,
    name: String,
) -> Result<Option<u16>, String> {
    let controller = app
        .state::<CoreManager>()
        .controller()
        .map_err(|err| err.to_string())?;
    tauri::async_runtime::spawn_blocking(move || controller.delay_gemini(&name))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}
