use crate::{
    agents::{self, AgentsManager},
    core_manager::CoreManager,
    monitor::Monitor,
};
use serde::Deserialize;
use std::sync::atomic::{AtomicU8, Ordering};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, Window, WindowEvent,
};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

const TRAY_ID: &str = "agent-proxy-hub";
const SHOW: &str = "tray-show";
const CHECK_UPDATE: &str = "tray-check-update";
const QUIT: &str = "tray-quit";
const LAUNCH: &str = "tray-launch:";
const RUNNING: u8 = 0;
const STOPPING: u8 = 1;
const STOPPED: u8 = 2;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShutdownMode {
    GracefulCloseAll,
    ProxyOnly,
}

#[derive(Default)]
pub struct Shutdown(AtomicU8);

impl Shutdown {
    pub fn started(&self) -> bool {
        self.0.load(Ordering::Acquire) != RUNNING
    }

    pub fn finished(&self) -> bool {
        self.0.load(Ordering::Acquire) == STOPPED
    }
}

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let menu = menu(app, &available_agents(app), available_update_version(app).as_deref())?;
    let mut tray = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("AgentProxyHub")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| handle_menu(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

pub(crate) fn handle_menu(app: &AppHandle, id: &str) {
    match id {
        SHOW => show_window(app),
        CHECK_UPDATE => {
            show_window(app);
            let _ = app.emit("tray-open-update", ());
        }
        QUIT => request_quit(app.clone()),
        _ => {
            if let Some(agent) = id.strip_prefix(LAUNCH) {
                launch(app.clone(), agent.to_owned());
            }
        }
    }
}

pub fn refresh(app: &AppHandle) {
    if app.state::<Shutdown>().started() {
        return;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let agents = available_agents(&handle);
        let update_version = available_update_version(&handle);
        let ui = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            if let Some(tray) = ui.tray_by_id(TRAY_ID) {
                if let Ok(menu) = menu(&ui, &agents, update_version.as_deref()) {
                    let _ = tray.set_menu(Some(menu));
                }
            }
        });
    });
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        let app = window.app_handle();
        if window.label() == "main"
            && app.tray_by_id(TRAY_ID).is_some()
            && !app.state::<Shutdown>().started()
            && window.hide().is_ok()
        {
            api.prevent_close();
        }
    }
}

pub fn request_quit(app: AppHandle) {
    if app.state::<Shutdown>().started() {
        return;
    }
    let running_agents = crate::data_dir(&app)
        .ok()
        .map(|dir| app.state::<AgentsManager>().running_summaries(&dir))
        .unwrap_or_default();

    if !running_agents.is_empty() && app.get_webview_window("main").is_some() {
        show_window(&app);
        let _ = app.emit("exit-requested-with-agents", running_agents);
        return;
    }

    execute_shutdown(app, ShutdownMode::ProxyOnly);
}

pub fn execute_shutdown(app: AppHandle, mode: ShutdownMode) {
    if app
        .state::<Shutdown>()
        .0
        .compare_exchange(RUNNING, STOPPING, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    app.state::<Monitor>().stop_all();
    tauri::async_runtime::spawn_blocking(move || {
        let agents = app.state::<AgentsManager>();
        if matches!(mode, ShutdownMode::GracefulCloseAll) {
            agents.stop_all_agents_gracefully();
        }
        agents.stop_host();
        let _ = app.state::<CoreManager>().stop();
        app.state::<crate::updater::UpdateManager>()
            .launch_install_on_exit_if_scheduled(&app);
        app.state::<Shutdown>().0.store(STOPPED, Ordering::Release);
        app.exit(0);
    });
}

/// Synchronously stops monitor, optional managed agents, ProxyLane host, and mihomo core
/// so an in-app NSIS upgrade can overwrite installed binaries without file locks.
pub(crate) fn shutdown_for_update(app: &AppHandle, mode: ShutdownMode) -> std::io::Result<()> {
    if app
        .state::<Shutdown>()
        .0
        .compare_exchange(RUNNING, STOPPING, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err(std::io::Error::other("应用正在退出或更新中。"));
    }
    app.state::<Monitor>().stop_all();
    let agents = app.state::<AgentsManager>();
    if matches!(mode, ShutdownMode::GracefulCloseAll) {
        agents.stop_all_agents_gracefully();
    }
    agents.stop_host();
    if let Err(err) = app.state::<CoreManager>().stop() {
        app.state::<Shutdown>().0.store(RUNNING, Ordering::Release);
        return Err(err);
    }
    app.state::<Shutdown>().0.store(STOPPED, Ordering::Release);
    Ok(())
}

pub(crate) fn restore_running_after_update_failure(app: &AppHandle) {
    app.state::<Shutdown>().0.store(RUNNING, Ordering::Release);
}

pub fn show_window_on_main_thread(app: &AppHandle) {
    let ui = app.clone();
    let _ = app.run_on_main_thread(move || {
        show_window(&ui);
    });
}

pub fn show_window(app: &AppHandle) {
    if app.state::<Shutdown>().started() {
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn launch(app: AppHandle, id: String) {
    if app.state::<Shutdown>().started() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let result = crate::launch_agent_inner(app.clone(), id)
            .await
            .map_err(|err| err.to_string());
        if let Err(error) = result {
            if !app.state::<Shutdown>().started() {
                show_window(&app);
                app.dialog()
                    .message(error)
                    .title("无法代理启动 Agent")
                    .kind(MessageDialogKind::Error)
                    .show(|_| {});
            }
        }
    });
}

fn available_agents(app: &AppHandle) -> Vec<(String, String, bool)> {
    let Ok(dir) = crate::data_dir(app) else {
        return Vec::new();
    };
    let agents_mgr = app.state::<AgentsManager>();
    agents::read(&dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|item| {
            !item.exe_path.is_empty() || (item.is_uwp && !item.uwp_package_name.is_empty())
        })
        .map(|item| {
            let running = agents_mgr.is_agent_running(&item.id);
            (item.id, item.name, running)
        })
        .collect()
}

fn available_update_version(app: &AppHandle) -> Option<String> {
    app.try_state::<crate::updater::UpdateManager>()
        .and_then(|mgr| mgr.available_version_for_tray())
}

fn install_on_exit_version(app: &AppHandle) -> Option<String> {
    app.try_state::<crate::updater::UpdateManager>()
        .and_then(|mgr| mgr.install_on_exit_version_for_tray())
}

fn menu(
    app: &AppHandle,
    entries: &[(String, String, bool)],
    update_version: Option<&str>,
) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::new(app)?;
    menu.append(&MenuItem::with_id(
        app,
        SHOW,
        "打开 AgentProxyHub",
        true,
        None::<&str>,
    )?)?;
    let agents = Submenu::new(app, "代理启动 Agent", !entries.is_empty())?;
    for (id, name, running) in entries {
        let name = name.replace('&', "&&").replace(['\n', '\r', '\t'], " ");
        let label = if *running {
            format!("{name}（运行中）")
        } else {
            name
        };
        agents.append(&MenuItem::with_id(
            app,
            format!("{LAUNCH}{id}"),
            label,
            !running,
            None::<&str>,
        )?)?;
    }
    menu.append(&agents)?;
    let update_label = match update_version {
        Some(ver) => format!("更新可用 (v{ver})…"),
        None => "检查更新".to_owned(),
    };
    menu.append(&MenuItem::with_id(
        app,
        CHECK_UPDATE,
        update_label,
        true,
        None::<&str>,
    )?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let quit_label = match install_on_exit_version(app) {
        Some(ver) => format!("彻底退出并安装 v{ver}"),
        None => "彻底退出".to_owned(),
    };
    menu.append(&MenuItem::with_id(
        app,
        QUIT,
        quit_label,
        true,
        None::<&str>,
    )?)?;
    Ok(menu)
}
