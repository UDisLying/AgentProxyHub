use crate::{
    adapters::storage::settings::{self, SettingsPatch, SettingsPublic},
    application::agents::AgentsManager,
    application::core::CoreManager,
    application::{
        self,
        settings::apply::{self, SettingsError, SettingsSaveResult},
    },
    check_running, data_dir,
    desktop::events::make_core_change_notifier,
};
use std::{io, sync::Arc};
use tauri::{AppHandle, Manager};

#[tauri::command]
pub(crate) async fn get_settings(app: AppHandle) -> Result<SettingsPublic, String> {
    let dir = data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || settings::load(&dir).map(|s| s.to_public()))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub(crate) async fn save_settings(
    app: AppHandle,
    patch: SettingsPatch,
) -> Result<SettingsSaveResult, SettingsError> {
    tauri::async_runtime::spawn_blocking(move || {
        let _change = application::config::lock()?;
        check_running(&app)?;
        let dir = data_dir(&app).map_err(io::Error::other)?;
        let core = app.state::<CoreManager>();
        let agents = app.state::<AgentsManager>();
        apply::save(
            apply::Desktop {
                dir: &dir,
                core: &core,
                agents: &agents,
                notify: Arc::new(make_core_change_notifier(app.clone())),
            },
            patch,
        )
    })
    .await
    .map_err(|e| io::Error::other(e.to_string()))?
}
