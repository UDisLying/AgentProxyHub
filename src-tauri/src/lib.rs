#![cfg(windows)]

mod agent_detect;
mod agents;
mod config_gen;
mod core_manager;
mod mihomo;
mod monitor;
mod proxylane;
mod single_instance;
mod tray;
mod uwp_helper;
mod windows_job;

use agents::{AgentConfig, AgentStatus, Agents};
use core_manager::{CoreManager, CoreStatus};
use mihomo::Nodes;
use monitor::Monitor;
use std::{
    io,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tauri::{ipc::Channel, AppHandle, Emitter, Manager, RunEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

async fn with_core<T: Send + 'static>(
    app: AppHandle,
    action: impl FnOnce(&mut CoreManager) -> io::Result<T> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Mutex<CoreManager>>();
        let mut core = state.lock().map_err(|err| err.to_string())?;
        action(&mut core).map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
async fn core_status(app: AppHandle) -> Result<CoreStatus, String> {
    with_core(app, CoreManager::status).await
}

#[tauri::command]
async fn core_start(app: AppHandle) -> Result<CoreStatus, String> {
    let data_dir = data_dir(&app)?;
    let lifecycle = app.clone();
    with_core(app, move |core| {
        check_running(&lifecycle)?;
        core.start(&data_dir)
    })
    .await
}

fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .data_dir()
        .map_err(|err| err.to_string())?
        .join("AgentProxyHub"))
}

#[tauri::command]
async fn core_stop(app: AppHandle) -> Result<(), String> {
    with_core(app, CoreManager::stop).await
}

fn check_running(app: &AppHandle) -> io::Result<()> {
    if app.state::<tray::Shutdown>().started() {
        return Err(io::Error::other("AgentProxyHub 正在退出。"));
    }
    Ok(())
}

#[tauri::command]
async fn start_monitor(
    app: AppHandle,
    id: String,
    events: Channel<monitor::Event>,
) -> Result<(), String> {
    let secret = with_core(app.clone(), |core| {
        Ok(core.controller()?.secret().to_owned())
    })
    .await?;
    check_running(&app).map_err(|err| err.to_string())?;
    app.state::<Monitor>().start(id, secret, events)
}

#[tauri::command]
fn stop_monitor(app: AppHandle, id: String) {
    app.state::<Monitor>().stop(&id);
}

#[tauri::command]
async fn has_subscription(app: AppHandle) -> Result<bool, String> {
    let dir = data_dir(&app)?;
    with_core(app, move |_| {
        let yaml = config_gen::read(&dir)?;
        Ok(config_gen::subscription(yaml.as_deref())?.is_some())
    })
    .await
}

#[tauri::command]
async fn save_subscription(app: AppHandle, url: String) -> Result<(), String> {
    let dir = data_dir(&app)?;
    with_core(app, move |core| core.save_subscription(&dir, &url)).await
}

#[tauri::command]
async fn list_nodes(app: AppHandle) -> Result<Nodes, String> {
    with_core(app, |core| core.controller()?.list()).await
}

#[tauri::command]
async fn update_jms(app: AppHandle) -> Result<Nodes, String> {
    with_core(app, |core| {
        let controller = core.controller()?;
        controller.update_provider()?;
        controller.list()
    })
    .await
}

#[tauri::command]
async fn select_node(app: AppHandle, name: String) -> Result<Nodes, String> {
    with_core(app, move |core| {
        let controller = core.controller()?;
        controller.select(&name)?;
        controller.list()
    })
    .await
}

#[tauri::command]
async fn measure_node(app: AppHandle, name: String) -> Result<Option<u16>, String> {
    let controller = with_core(app, CoreManager::controller).await?;
    tauri::async_runtime::spawn_blocking(move || controller.delay(&name))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())
}

async fn with_agents<T: Send + 'static>(
    app: AppHandle,
    action: impl FnOnce(&mut Agents) -> io::Result<T> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Mutex<Agents>>();
        let mut agents = state.lock().map_err(|err| err.to_string())?;
        action(&mut agents).map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
async fn get_agents(app: AppHandle) -> Result<Vec<AgentConfig>, String> {
    let dir = data_dir(&app)?;
    with_agents(app, move |_| agents::read(&dir)).await
}

#[tauri::command]
async fn save_agent(app: AppHandle, agent: AgentConfig) -> Result<(), String> {
    let dir = data_dir(&app)?;
    with_agents(app.clone(), move |_| agents::save(&dir, agent)).await?;
    tray::refresh(&app);
    Ok(())
}

#[tauri::command]
async fn delete_agent(app: AppHandle, id: String) -> Result<(), String> {
    let dir = data_dir(&app)?;
    with_agents(app.clone(), move |agents| agents.remove(&dir, &id)).await?;
    tray::refresh(&app);
    Ok(())
}

#[tauri::command]
async fn get_running_agents(app: AppHandle) -> Result<Vec<AgentStatus>, String> {
    with_agents(app, |agents| Ok(agents.statuses())).await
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

pub(crate) async fn launch_agent_inner(app: AppHandle, id: String) -> Result<u32, io::Error> {
    with_core(app.clone(), |core| core.controller().map(|_| ()))
        .await
        .map_err(io::Error::other)?;
    let dir = data_dir(&app).map_err(io::Error::other)?;
    let state_app = app.clone();
    let event_app = app.clone();
    let agent_id = id.clone();
    let pid = tauri::async_runtime::spawn_blocking(move || {
        let state = state_app.state::<Mutex<Agents>>();
        let mut agents = state.lock().map_err(|err| io::Error::other(err.to_string()))?;
        check_running(&event_app)?;
        let target = agents.start(&dir, &id)?;
        let pid = target.pid();
        let watch = target.clone();
        let watch_id = id.clone();
        let watcher = std::thread::Builder::new()
            .name(format!("agent-{pid}"))
            .spawn(move || {
                watch.wait_for_exit();
                let state = event_app.state::<Mutex<Agents>>();
                if let Ok(mut agents) = state.lock() {
                    let current = agents
                        .running
                        .get(&watch_id)
                        .is_some_and(|target| Arc::ptr_eq(target, &watch));
                    if current {
                        agents.running.remove(&watch_id);
                    }
                }
                let _ = event_app.emit("agent-exited", AgentStatus { id: watch_id, pid });
                tray::refresh(&event_app);
            });
        if let Err(err) = watcher {
            agents.running.remove(&id);
            let _ = target.kill();
            return Err(err);
        }
        Ok(pid)
    })
    .await
    .map_err(|err| io::Error::other(err.to_string()))??;
    let _ = app.emit("agent-started", AgentStatus { id: agent_id, pid });
    tray::refresh(&app);
    Ok(pid)
}

#[tauri::command]
async fn launch_agent(app: AppHandle, id: String) -> Result<u32, String> {
    match launch_agent_inner(app.clone(), id).await {
        Ok(pid) => Ok(pid),
        Err(err) => {
            let message = err.to_string();
            if err.kind() == io::ErrorKind::AlreadyExists && !app.state::<tray::Shutdown>().started()
            {
                app.dialog()
                    .message(message.clone())
                    .title("应用已在运行")
                    .kind(MessageDialogKind::Warning)
                    .show(|_| {});
            }
            Err(message)
        }
    }
}

#[tauri::command]
async fn kill_agent(app: AppHandle, pid: u32) -> Result<(), String> {
    with_agents(app, move |agents| {
        let process = agents
            .running
            .values()
            .find(|target| target.pid() == pid && target.is_running())
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到正在托管的 Agent。"))?;
        process.kill()
    })
    .await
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

pub fn run() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new(windows_job::STOP_HELPER)) {
        let result = args
            .next()
            .and_then(|arg| arg.to_str()?.parse::<u32>().ok())
            .filter(|pid| *pid != 0 && *pid != u32::MAX)
            .is_some_and(|pid| windows_job::send_break(pid).is_ok());
        std::process::exit(if result { 0 } else { 1 });
    }

    let _single_instance = match single_instance::SingleInstanceGuard::acquire() {
        Ok(Some(guard)) => guard,
        Ok(None) => {
            single_instance::notify_already_running();
            return;
        }
        Err(err) => {
            eprintln!("single instance check failed: {err}");
            return;
        }
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Mutex::new(CoreManager::default()))
        .manage(Mutex::new(Agents::default()))
        .manage(Monitor::default())
        .manage(tray::Shutdown::default())
        .setup(|app| {
            tray::install(app.handle())?;
            Ok(())
        })
        .on_window_event(tray::on_window_event)
        .invoke_handler(tauri::generate_handler![
            core_status,
            core_start,
            core_stop,
            start_monitor,
            stop_monitor,
            has_subscription,
            save_subscription,
            list_nodes,
            update_jms,
            select_node,
            measure_node,
            get_agents,
            save_agent,
            delete_agent,
            get_running_agents,
            pick_agent_exe,
            launch_agent,
            kill_agent,
            fix_uwp_loopback,
            detect_agents,
            list_uwp_apps,
        ])
        .build(tauri::generate_context!())
        .expect("failed to initialize AgentProxyHub")
        .run(|app, event| {
            if let RunEvent::ExitRequested { api, .. } = event {
                if !app.state::<tray::Shutdown>().finished() {
                    api.prevent_exit();
                    tray::quit(app.clone());
                }
            }
        });
}
