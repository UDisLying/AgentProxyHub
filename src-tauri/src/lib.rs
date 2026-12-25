#![cfg(windows)]

mod agent_detect;
mod agents;
mod app_icon;
mod autostart;
mod config_gen;
mod core_manager;
mod mihomo;
mod monitor;
mod proxylane;
mod settings;
mod single_instance;
mod tray;
mod update_handoff;
mod updater;
mod uwp_helper;
mod windows_job;

use agents::{AgentConfig, AgentStatus, AgentsManager, RunningAgentSummary};
use core_manager::{CoreManager, CoreStatus, ProxySelfTestResult};
use mihomo::Nodes;
use monitor::Monitor;
use serde::Serialize;
use settings::{SettingsPatch, SettingsPublic};
use std::{io, path::PathBuf, sync::Arc};
use tauri::{ipc::Channel, AppHandle, Emitter, Manager, RunEvent};
use tauri_plugin_dialog::DialogExt;

const UNMANAGED_CONFLICT_PREFIX: &str = "[UNMANAGED_CONFLICT]";
const TAKEOVER_TIMEOUT_PREFIX: &str = "[TAKEOVER_TIMEOUT]";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingsSaveResult {
    settings: SettingsPublic,
    core_status: CoreStatus,
    port_changed_with_running_agents: usize,
}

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
    if app.state::<tray::Shutdown>().started() {
        return Err(io::Error::other("AgentProxyHub 正在退出。"));
    }
    Ok(())
}

fn make_core_change_notifier(app: AppHandle) -> impl Fn() + Send + Sync + 'static {
    move || {
        if let Ok(status) = app.state::<CoreManager>().status() {
            let _ = app.emit("core-changed", status);
        }
    }
}

#[tauri::command]
async fn core_status(app: AppHandle) -> Result<CoreStatus, String> {
    app.state::<CoreManager>()
        .status()
        .map_err(|err| err.to_string())
}

#[tauri::command]
async fn core_start(app: AppHandle) -> Result<CoreStatus, String> {
    let dir = data_dir(&app)?;
    let lifecycle = app.clone();
    let core = app.state::<CoreManager>().inner().clone();
    let notifier = make_core_change_notifier(app);
    tauri::async_runtime::spawn_blocking(move || {
        check_running(&lifecycle)?;
        core.start(&dir, notifier)
    })
    .await
    .map_err(|err| err.to_string())?
    .map_err(|err| err.to_string())
}

#[tauri::command]
async fn core_stop(app: AppHandle) -> Result<(), String> {
    let core = app.state::<CoreManager>().inner().clone();
    app.state::<Monitor>().reset_tracker();
    let notify_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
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
async fn test_proxy_chain(app: AppHandle) -> Result<ProxySelfTestResult, String> {
    let core = app.state::<CoreManager>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.test_proxy_chain())
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

#[tauri::command]
async fn get_settings(app: AppHandle) -> Result<SettingsPublic, String> {
    let dir = data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || settings::load(&dir).map(|s| s.to_public()))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

#[tauri::command]
async fn save_settings(app: AppHandle, patch: SettingsPatch) -> Result<SettingsSaveResult, String> {
    let dir = data_dir(&app)?;
    let core = app.state::<CoreManager>().inner().clone();
    let agents_mgr = app.state::<AgentsManager>().inner().clone();
    let notifier = make_core_change_notifier(app.clone());

    tauri::async_runtime::spawn_blocking(move || -> io::Result<SettingsSaveResult> {
        check_running(&app)?;
        settings::validate_mixed_port(patch.mixed_port)?;
        let (cleaned_rules, _) = settings::clean_and_validate_direct_rules(&patch.direct_rules)?;

        let previous = settings::load(&dir)?;
        let mut next = previous.clone();
        next.mixed_port = patch.mixed_port;
        next.routing_mode = patch.routing_mode;
        next.direct_rules = cleaned_rules;
        next.auto_start_core = patch.auto_start_core;
        next.auto_check_updates = patch.auto_check_updates;

        if previous.auto_start_on_boot != patch.auto_start_on_boot {
            autostart::set_enabled(patch.auto_start_on_boot)?;
        }
        next.auto_start_on_boot = patch.auto_start_on_boot;
        settings::save(&dir, &next)?;

        let port_changed = previous.mixed_port != next.mixed_port;
        let running_count = if port_changed {
            agents_mgr.reconfigure_port(&dir, next.mixed_port)?;
            agents_mgr.running_summaries(&dir).len()
        } else {
            0
        };

        let core_status = core.apply_settings(&dir, &previous, &next, notifier)?;
        Ok(SettingsSaveResult {
            settings: next.to_public(),
            core_status,
            port_changed_with_running_agents: running_count,
        })
    })
    .await
    .map_err(|err| err.to_string())?
    .map_err(|err| err.to_string())
}

#[tauri::command]
async fn start_monitor(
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
        events,
    )
}

#[tauri::command]
fn stop_monitor(app: AppHandle, id: String) {
    app.state::<Monitor>().stop(&id);
}

#[tauri::command]
async fn has_subscription(app: AppHandle) -> Result<bool, String> {
    let dir = data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        Ok::<bool, io::Error>(settings::load(&dir)?.subscription_url.is_some())
    })
    .await
    .map_err(|err| err.to_string())?
    .map_err(|err| err.to_string())
}

#[tauri::command]
async fn save_subscription(app: AppHandle, url: String) -> Result<(), String> {
    let dir = data_dir(&app)?;
    let core = app.state::<CoreManager>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.save_subscription(&dir, &url))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

#[tauri::command]
async fn list_nodes(app: AppHandle) -> Result<Nodes, String> {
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
async fn update_jms(app: AppHandle) -> Result<Nodes, String> {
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
async fn select_node(app: AppHandle, name: String) -> Result<Nodes, String> {
    let dir = data_dir(&app)?;
    let core = app.state::<CoreManager>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.select_and_persist_node(&dir, &name))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

#[tauri::command]
async fn measure_node(app: AppHandle, name: String) -> Result<Option<u16>, String> {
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
async fn measure_node_gemini(app: AppHandle, name: String) -> Result<Option<u16>, String> {
    let controller = app
        .state::<CoreManager>()
        .controller()
        .map_err(|err| err.to_string())?;
    tauri::async_runtime::spawn_blocking(move || controller.delay_gemini(&name))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

#[tauri::command]
async fn get_agents(app: AppHandle) -> Result<Vec<AgentConfig>, String> {
    let dir = data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || agents::read(&dir))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

#[tauri::command]
async fn save_agent(app: AppHandle, agent: AgentConfig) -> Result<(), String> {
    let dir = data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || agents::save(&dir, agent))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())?;
    tray::refresh(&app);
    Ok(())
}

#[tauri::command]
async fn delete_agent(app: AppHandle, id: String) -> Result<(), String> {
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
async fn get_running_agents(app: AppHandle) -> Result<Vec<AgentStatus>, String> {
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
async fn get_running_agent_summaries(app: AppHandle) -> Result<Vec<RunningAgentSummary>, String> {
    let dir = data_dir(&app)?;
    let agents_mgr = app.state::<AgentsManager>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || agents_mgr.running_summaries(&dir))
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
async fn get_agent_icons(
    app: AppHandle,
    requests: Vec<app_icon::AgentIconRequest>,
) -> Result<std::collections::HashMap<String, String>, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        app_clone.state::<app_icon::IconCache>().resolve_batch(requests)
    })
    .await
    .map_err(|err| err.to_string())
}

#[tauri::command]
async fn pick_agent_exe(app: AppHandle) -> Result<Option<String>, String> {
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

async fn ensure_core_running_for_agent(app: &AppHandle) -> io::Result<u16> {
    let dir = data_dir(app).map_err(io::Error::other)?;
    let core = app.state::<CoreManager>().inner().clone();
    if let Ok(status) = core.status() {
        if status.running {
            return Ok(status.mixed_port);
        }
    }
    let lifecycle = app.clone();
    let notifier = make_core_change_notifier(app.clone());
    let started = tauri::async_runtime::spawn_blocking(move || {
        check_running(&lifecycle)?;
        core.start(&dir, notifier)
    })
    .await
    .map_err(|err| io::Error::other(err.to_string()))??;
    Ok(started.mixed_port)
}

fn spawn_agent_exit_watcher(
    app: AppHandle,
    agents_mgr: AgentsManager,
    id: String,
    target: Arc<proxylane::AgentProcess>,
) -> io::Result<u32> {
    let pid = target.pid();
    let watch = target.clone();
    let watch_id = id.clone();
    let event_app = app.clone();
    let mgr_clone = agents_mgr.clone();

    let watcher = std::thread::Builder::new()
        .name(format!("agent-{pid}"))
        .spawn(move || {
            watch.wait_for_exit();
            let final_pid = watch.pid();
            mgr_clone.remove_if_same(&watch_id, &watch);
            let _ = event_app.emit(
                "agent-exited",
                AgentStatus {
                    id: watch_id,
                    pid: final_pid,
                    active_connections: 0,
                    total_connections: 0,
                },
            );
            tray::refresh(&event_app);
        });

    if let Err(err) = watcher {
        agents_mgr.remove_if_same(&id, &target);
        let _ = target.stop_gracefully();
        return Err(err);
    }

    let _ = app.emit(
        "agent-started",
        AgentStatus {
            id,
            pid,
            active_connections: 0,
            total_connections: 0,
        },
    );
    tray::refresh(&app);
    Ok(pid)
}

pub(crate) async fn launch_agent_inner(app: AppHandle, id: String) -> Result<u32, io::Error> {
    let mixed_port = ensure_core_running_for_agent(&app).await?;
    let dir = data_dir(&app).map_err(io::Error::other)?;
    let agents_mgr = app.state::<AgentsManager>().inner().clone();
    let lifecycle = app.clone();
    let launch_id = id.clone();
    let mgr_for_spawn = agents_mgr.clone();

    let target = tauri::async_runtime::spawn_blocking(move || {
        check_running(&lifecycle)?;
        mgr_for_spawn.start(&dir, &launch_id, mixed_port)
    })
    .await
    .map_err(|err| io::Error::other(err.to_string()))??;

    spawn_agent_exit_watcher(app, agents_mgr, id, target)
}

#[tauri::command]
async fn launch_agent(app: AppHandle, id: String) -> Result<u32, String> {
    let already_managed = app.state::<AgentsManager>().is_agent_running(&id);
    match launch_agent_inner(app, id).await {
        Ok(pid) => Ok(pid),
        Err(err) => {
            if err.kind() == io::ErrorKind::AlreadyExists && !already_managed {
                Err(format!("{UNMANAGED_CONFLICT_PREFIX}{err}"))
            } else {
                Err(err.to_string())
            }
        }
    }
}

#[tauri::command]
async fn relaunch_agent_takeover(app: AppHandle, id: String, force: bool) -> Result<u32, String> {
    let mixed_port = ensure_core_running_for_agent(&app)
        .await
        .map_err(|err| err.to_string())?;
    let dir = data_dir(&app)?;
    let agents_mgr = app.state::<AgentsManager>().inner().clone();
    let lifecycle = app.clone();
    let launch_id = id.clone();
    let mgr_for_spawn = agents_mgr.clone();

    let result = tauri::async_runtime::spawn_blocking(move || {
        check_running(&lifecycle)?;
        mgr_for_spawn.takeover_and_start(&dir, &launch_id, mixed_port, force)
    })
    .await
    .map_err(|err| err.to_string())?;

    match result {
        Ok(target) => spawn_agent_exit_watcher(app, agents_mgr, id, target)
            .map_err(|err| err.to_string()),
        Err(err) if err.kind() == io::ErrorKind::TimedOut && !force => {
            Err(format!("{TAKEOVER_TIMEOUT_PREFIX}{err}"))
        }
        Err(err) => Err(err.to_string()),
    }
}

#[tauri::command]
async fn kill_agent(app: AppHandle, pid: u32) -> Result<(), String> {
    let agents_mgr = app.state::<AgentsManager>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || agents_mgr.stop_by_pid(pid))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

#[tauri::command]
fn confirm_app_exit(app: AppHandle, mode: tray::ShutdownMode) {
    tray::execute_shutdown(app, mode);
}

#[tauri::command]
async fn fix_uwp_loopback(package_name: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || uwp_helper::fix_loopback(package_name.trim()))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

#[tauri::command]
async fn detect_agents() -> Result<Vec<agent_detect::DetectedAgent>, String> {
    tauri::async_runtime::spawn_blocking(agent_detect::detect_agents)
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
async fn list_uwp_apps() -> Result<Vec<uwp_helper::InstalledUwpApp>, String> {
    tauri::async_runtime::spawn_blocking(uwp_helper::list_installed_packages)
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
async fn get_update_state(app: AppHandle) -> Result<updater::UpdateState, String> {
    Ok(app.state::<updater::UpdateManager>().snapshot(&app))
}

#[tauri::command]
async fn check_for_updates(app: AppHandle, manual: bool) -> Result<updater::UpdateState, String> {
    let mgr = app.state::<updater::UpdateManager>().inner().clone();
    mgr.check(&app, manual).await
}

#[tauri::command]
async fn download_update(
    app: AppHandle,
    events: Channel<updater::UpdateProgressEvent>,
) -> Result<updater::UpdateState, String> {
    let mgr = app.state::<updater::UpdateManager>().inner().clone();
    mgr.download(&app, events).await
}

#[tauri::command]
async fn install_downloaded_update(
    app: AppHandle,
    mode: tray::ShutdownMode,
) -> Result<(), String> {
    let mgr = app.state::<updater::UpdateManager>().inner().clone();
    mgr.install(&app, mode).await
}

#[tauri::command]
async fn set_install_on_exit(
    app: AppHandle,
    enabled: bool,
) -> Result<updater::UpdateState, String> {
    app.state::<updater::UpdateManager>()
        .set_install_on_exit(&app, enabled)
}

#[tauri::command]
async fn skip_update_version(
    app: AppHandle,
    version: String,
) -> Result<updater::UpdateState, String> {
    app.state::<updater::UpdateManager>()
        .skip_version(&app, version)
}

#[tauri::command]
fn open_release_page(url: String) -> Result<(), String> {
    updater::open_release_page(&url)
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
        .manage(app_icon::IconCache::default())
        .manage(Monitor::default())
        .manage(tray::Shutdown::default())
        .manage(updater::UpdateManager::default())
        .setup(move |app| {
            let handle = app.handle().clone();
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
                        let notifier = make_core_change_notifier(boot_app);
                        let _ = core.start(&dir, notifier);
                    });
                }
            }

            handle.state::<updater::UpdateManager>().restore_from_disk(&handle);
            updater::spawn_startup_auto_check(handle);
            Ok(())
        })
        .on_window_event(tray::on_window_event)
        .invoke_handler(tauri::generate_handler![
            core_status,
            core_start,
            core_stop,
            test_proxy_chain,
            get_settings,
            save_settings,
            start_monitor,
            stop_monitor,
            has_subscription,
            save_subscription,
            list_nodes,
            update_jms,
            select_node,
            measure_node,
            measure_node_gemini,
            get_agents,
            save_agent,
            delete_agent,
            get_running_agents,
            get_running_agent_summaries,
            get_agent_icons,
            pick_agent_exe,
            launch_agent,
            relaunch_agent_takeover,
            kill_agent,
            confirm_app_exit,
            fix_uwp_loopback,
            detect_agents,
            list_uwp_apps,
            get_update_state,
            check_for_updates,
            download_update,
            install_downloaded_update,
            set_install_on_exit,
            skip_update_version,
            open_release_page,
        ])
        .build(tauri::generate_context!())
        .expect("failed to initialize AgentProxyHub")
        .run(|app, event| {
            if let RunEvent::ExitRequested { api, .. } = event {
                if !app.state::<tray::Shutdown>().finished() {
                    api.prevent_exit();
                    tray::request_quit(app.clone());
                }
            }
        });
}
