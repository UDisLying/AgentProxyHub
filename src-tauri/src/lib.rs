#![cfg(windows)]

mod adapters;
mod application;
mod desktop;
mod update_handoff;

use adapters::{
    storage::settings,
    windows::{autostart, icons as app_icon, job as windows_job, single_instance},
};
use application::{
    agents::{launch::Confirmations, AgentsManager},
    core::CoreManager,
    lifecycle,
    monitor::Monitor,
    updates as updater,
};
use desktop::{events::make_core_change_notifier, tray};
use std::{io, path::PathBuf};
use tauri::{AppHandle, Manager, RunEvent};

pub(crate) fn ensure_rustls_crypto_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        // Match `tauri-plugin-updater`'s `ring` backend (avoids pulling `aws-lc-rs` native builds).
        // Only returns Err if another thread installed a process-wide provider first.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}

pub(crate) fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .data_dir()
        .map_err(|err| err.to_string())?
        .join("AgentProxyHub"))
}

fn check_running(app: &AppHandle) -> io::Result<()> {
    app.state::<lifecycle::Shutdown>().ensure_running()
}

pub fn run() {
    let raw_args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if raw_args.first().map(std::ffi::OsString::as_os_str)
        == Some(std::ffi::OsStr::new(windows_job::STOP_HELPER))
    {
        let result = raw_args
            .get(1)
            .and_then(|arg| arg.to_str()?.parse::<u32>().ok())
            .filter(|pid| *pid != 0 && *pid != u32::MAX)
            .is_some_and(|pid| windows_job::send_break(pid).is_ok());
        std::process::exit(if result { 0 } else { 1 });
    }

    let start_minimized = raw_args
        .iter()
        .any(|arg| arg == std::ffi::OsStr::new(autostart::MINIMIZED_ARG));

    let single_instance = match single_instance::SingleInstanceGuard::acquire() {
        Ok(Some(guard)) => guard,
        Ok(None) => {
            single_instance::notify_or_activate_existing();
            return;
        }
        Err(err) => {
            eprintln!("single instance check failed: {err}");
            return;
        }
    };

    ensure_rustls_crypto_provider();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(CoreManager::default())
        .manage(AgentsManager::default())
        .manage(Confirmations::default())
        .manage(app_icon::IconCache::default())
        .manage(Monitor::default())
        .manage(lifecycle::Shutdown::default())
        .manage(updater::UpdateManager::default())
        .setup(move |app| {
            let handle = app.handle().clone();
            application::bootstrap::initialize(&handle);
            tray::install(&handle)?;

            let wakeup_handle = handle.clone();
            single_instance.spawn_activation_listener(move || {
                tray::show_window_on_main_thread(&wakeup_handle);
            });
            app.manage(single_instance::SingleInstanceHolder::new(single_instance));

            let resume_marker = data_dir(&handle)
                .ok()
                .and_then(|dir| updater::consume_resume_marker(&dir));

            if start_minimized && !resume_marker.as_ref().is_some_and(|m| m.show_window) {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.hide();
                }
            }

            if let Ok(dir) = data_dir(&handle) {
                let core = handle.state::<CoreManager>().inner().clone();
                core.sync_cached_port(&dir);
                let saved = settings::load(&dir).ok();
                if saved.as_ref().is_some_and(|s| s.auto_start_on_boot) {
                    autostart::sync_path_if_enabled();
                }
                let should_start_core = saved.as_ref().is_some_and(|s| s.auto_start_core)
                    || resume_marker.as_ref().is_some_and(|m| m.resume_core);
                if should_start_core {
                    let boot_app = handle.clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        let notifier = make_core_change_notifier(boot_app.clone());
                        if let Ok(_change) = application::config::lock() {
                            if check_running(&boot_app).is_ok() {
                                let _ = core.start(&dir, notifier);
                            }
                        }
                    });
                }
            }

            handle
                .state::<updater::UpdateManager>()
                .restore_from_disk(&handle);
            updater::spawn_startup_auto_check(handle);
            Ok(())
        })
        .on_window_event(tray::on_window_event)
        .invoke_handler(tauri::generate_handler![
            desktop::commands::core::core_status,
            desktop::commands::core::core_start,
            desktop::commands::core::core_stop,
            desktop::commands::core::test_proxy_chain,
            desktop::commands::settings::get_settings,
            desktop::commands::settings::save_settings,
            desktop::commands::monitor::start_monitor,
            desktop::commands::monitor::stop_monitor,
            desktop::commands::nodes::has_subscription,
            desktop::commands::nodes::save_subscription,
            desktop::commands::nodes::list_nodes,
            desktop::commands::nodes::update_jms,
            desktop::commands::nodes::select_node,
            desktop::commands::nodes::measure_node,
            desktop::commands::nodes::measure_node_gemini,
            desktop::commands::agents::get_agents,
            desktop::commands::agents::save_agent,
            desktop::commands::agents::delete_agent,
            desktop::commands::agents::get_running_agents,
            desktop::commands::agents::get_running_agent_summaries,
            desktop::commands::agents::get_agent_icons,
            desktop::commands::agents::pick_agent_exe,
            desktop::commands::agents::launch_agent,
            desktop::commands::agents::relaunch_agent_takeover,
            desktop::commands::agents::kill_agent,
            desktop::commands::lifecycle::confirm_app_exit,
            desktop::commands::agents::fix_uwp_loopback,
            desktop::commands::agents::detect_agents,
            desktop::commands::agents::import_agents,
            desktop::commands::agents::browser_executables,
            desktop::commands::agents::list_uwp_apps,
            desktop::commands::updates::get_update_state,
            desktop::commands::updates::check_for_updates,
            desktop::commands::updates::download_update,
            desktop::commands::updates::install_downloaded_update,
            desktop::commands::updates::set_install_on_exit,
            desktop::commands::updates::skip_update_version,
            desktop::commands::updates::open_release_page,
        ])
        .build(tauri::generate_context!())
        .expect("failed to initialize AgentProxyHub")
        .run(|app, event| {
            if let RunEvent::ExitRequested { api, .. } = event {
                if !app.state::<lifecycle::Shutdown>().finished() {
                    api.prevent_exit();
                    tray::request_quit(app.clone());
                }
            }
        });
}
