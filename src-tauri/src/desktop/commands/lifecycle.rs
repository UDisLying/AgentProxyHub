use crate::application::lifecycle;
use tauri::AppHandle;

#[tauri::command]
pub(crate) fn confirm_app_exit(app: AppHandle, mode: lifecycle::ShutdownMode) {
    lifecycle::execute_shutdown(app, mode);
}
