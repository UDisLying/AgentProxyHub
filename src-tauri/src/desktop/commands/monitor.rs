use crate::{
    application::core::CoreManager,
    application::monitor::{self, Monitor},
    check_running,
};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};

#[tauri::command]
pub(crate) async fn start_monitor(
    app: AppHandle,
    id: String,
    events: Channel<monitor::Event>,
) -> Result<(), String> {
    let controller = app
        .state::<CoreManager>()
        .controller()
        .map_err(|err| err.to_string())?;
    check_running(&app).map_err(|err| err.to_string())?;
    app.state::<Monitor>().start(
        id,
        controller.controller_port(),
        controller.secret().to_owned(),
        move |event| events.send(event).is_ok(),
    )
}

#[tauri::command]
pub(crate) fn stop_monitor(app: AppHandle, id: String) {
    app.state::<Monitor>().stop(&id);
}
