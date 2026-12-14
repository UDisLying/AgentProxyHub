use crate::{
    agent_detect,
    agents::{self, AgentConfig},
    uwp_helper,
    windows_job::{self, JobProcess},
};
use std::{
    collections::HashSet,
    env,
    ffi::OsString,
    fs, io,
    mem::size_of,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command},
    ptr::null,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{FILETIME, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            CreateEventW, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW,
            TerminateProcess, WaitForSingleObject, CREATE_NO_WINDOW, INFINITE,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
        },
    },
};

const PROFILE: &str = "AgentProxyHub";
const RUNTIME_DIR: &str = "runtime";
const BROWSER_PROFILES_DIR: &str = "browser-profiles";
const NO_PROXY_LIST: &str = "localhost,127.0.0.1,::1";
const CHROMIUM_BYPASS_LIST: &str = "localhost;127.0.0.1;[::1];<local>";
#[cfg(target_arch = "aarch64")]
const NATIVE_EXE: &str = "ProxyLaneARM64.exe";
#[cfg(not(target_arch = "aarch64"))]
const NATIVE_EXE: &str = "ProxyLane64.exe";

static LAUNCH_SEQ: AtomicU64 = AtomicU64::new(1);

pub(crate) struct ResolvedTarget {
    pub launch_spec: OsString,
    pub packaged_aumid: bool,
    pub launch_path: PathBuf,
    pub primary_identity: PathBuf,
    pub fallback_identities: Vec<PathBuf>,
}

impl ResolvedTarget {
    pub fn all_identities(&self) -> Vec<PathBuf> {
        let mut all = vec![self.primary_identity.clone()];
        for extra in &self.fallback_identities {
            if !all
                .iter()
                .any(|p| p.as_os_str().eq_ignore_ascii_case(extra.as_os_str()))
            {
                all.push(extra.clone());
            }
        }
        all
    }
}

pub struct AgentProcess {
    tracked: Mutex<(u32, Arc<OwnedHandle>)>,
    identities: Vec<PathBuf>,
    baseline_pids: HashSet<u32>,
}

impl AgentProcess {
    pub fn pid(&self) -> u32 {
        self.tracked.lock().map(|g| g.0).unwrap_or(0)
    }

    pub fn is_running(&self) -> bool {
        let Ok(mut guard) = self.tracked.lock() else {
            return false;
        };
        if matches!(wait_for(&guard.1, 0), Ok(false)) {
            return true;
        }
        if let Ok(Some((new_pid, new_handle))) =
            find_root_candidate(0, &self.identities, &self.baseline_pids)
        {
            *guard = (new_pid, Arc::new(new_handle));
            return true;
        }
        false
    }

    pub fn wait_for_exit(&self) {
        loop {
            let handle = {
                let Ok(guard) = self.tracked.lock() else {
                    return;
                };
                guard.1.clone()
            };
            let wait_done = matches!(wait_for(&handle, INFINITE), Ok(true));
            if wait_done {
                // Brief settle delay in case a Squirrel/wt.exe launcher stub just handed off to the real app exe.
                thread::sleep(Duration::from_millis(180));
                let Ok(mut guard) = self.tracked.lock() else {
                    return;
                };
                if matches!(wait_for(&guard.1, 0), Ok(false)) {
                    continue;
                }
                if let Ok(Some((new_pid, new_handle))) =
                    find_root_candidate(0, &self.identities, &self.baseline_pids)
                {
                    *guard = (new_pid, Arc::new(new_handle));
                    continue;
                }
                return;
            }
        }
    }

    pub fn stop_gracefully(&self) -> io::Result<()> {
        let root_pid = self.pid();
        if root_pid == 0 || !self.is_running() {
            return Ok(());
        }
        let tree = collect_process_tree_pids(&[root_pid]);
        windows_job::request_graceful_close_pids(&tree);

        let grace_deadline = Instant::now() + Duration::from_millis(3500);
        while Instant::now() < grace_deadline {
            if !self.is_running() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(100));
        }

        let current_pid = self.pid();
        terminate_process_tree(current_pid);
        let force_deadline = Instant::now() + Duration::from_millis(2000);
        while Instant::now() < force_deadline {
            if !self.is_running() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(80));
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "等待 Agent 退出超时。",
        ))
    }

    pub fn tree_signatures(&self) -> (HashSet<String>, HashSet<String>) {
        let mut paths = HashSet::new();
        let mut names = HashSet::new();
        for id_path in &self.identities {
            paths.insert(normalize_win_path(id_path));
            if let Some(name) = id_path.file_name().and_then(|n| n.to_str()) {
                names.insert(name.to_ascii_lowercase());
            }
        }
        let root_pid = self.pid();
        if root_pid != 0 {
            for pid in collect_process_tree_pids(&[root_pid]) {
                if let Some(img) = query_process_image_path(pid) {
                    paths.insert(normalize_win_path(&img));
                    if let Some(name) = img.file_name().and_then(|n| n.to_str()) {
                        names.insert(name.to_ascii_lowercase());
                    }
                }
            }
        }
        (paths, names)
    }
}

fn normalize_win_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    raw.strip_prefix(r"\\?\")
        .unwrap_or(&raw)
        .replace('/', "\\")
        .to_ascii_lowercase()
}

#[derive(Default)]
pub struct ProxyLaneHost {
    host: Option<JobProcess>,
    runtime_exe: Option<PathBuf>,
    active_port: Option<u16>,
}

impl ProxyLaneHost {
    pub fn reconfigure_port(&mut self, data_dir: &Path, mixed_port: u16) -> io::Result<()> {
        if self.active_port.is_some_and(|old| old != mixed_port) {
            // ProxyLaneHost uses SILENT_BREAKAWAY_OK, so stopping ProxyLane64.exe does not kill user IDEs.
            self.stop();
        }
        let runtime_exe = stage_runtime(data_dir, mixed_port)?;
        self.runtime_exe = Some(runtime_exe);
        self.active_port = Some(mixed_port);
        Ok(())
    }

    pub fn launch_agent(
        &mut self,
        data_dir: &Path,
        agent: &AgentConfig,
        mixed_port: u16,
    ) -> io::Result<AgentProcess> {
        let resolved = resolve_launch_target(agent)?;
        let identities = resolved.all_identities();
        let isolated_browser =
            uses_isolated_browser_profile(agent, &resolved.primary_identity);

        if !isolated_browser && !is_multi_instance_shell(&resolved.primary_identity) {
            let running_pids = find_running_by_identities(&identities)?;
            if !running_pids.is_empty() {
                let pid_list = running_pids
                    .iter()
                    .take(5)
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!(
                        "检测到「{}」已在非托管状态运行（PID: {}）。为确保代理注入生效，请确认保存工作后关闭旧实例并重启。",
                        agent.name, pid_list
                    ),
                ));
            }
        }

        let existing_pids: HashSet<u32> = find_running_by_identities(&identities)?
            .into_iter()
            .collect();

        let seq = LAUNCH_SEQ.fetch_add(1, Ordering::Relaxed);
        let event_name = format!(
            r"Local\AgentProxyHub.ProxyLane.{}.{}",
            std::process::id(),
            seq
        );
        let wide_event: Vec<_> = event_name.encode_utf16().chain([0]).collect();
        let ready = unsafe { CreateEventW(null(), 1, 0, wide_event.as_ptr()) };
        if ready.is_null() {
            return Err(io::Error::last_os_error());
        }
        let ready = unsafe { OwnedHandle::from_raw_handle(ready) };

        let proxy_url = format!("http://127.0.0.1:{mixed_port}");
        let isolated_dir = if isolated_browser && !has_user_data_dir_arg(&agent.args) {
            let dir = data_dir.join(BROWSER_PROFILES_DIR).join(&agent.id);
            fs::create_dir_all(&dir)?;
            Some(dir)
        } else {
            None
        };

        let target_args = build_target_args(
            &resolved.launch_path,
            &resolved.primary_identity,
            &agent.args,
            &proxy_url,
            isolated_dir.as_deref(),
        );

        // Browsers natively honor --proxy-server and run strict sandbox / App-Bound Encryption
        // protections; launching them directly avoids ProxyLane DLL injection breaking Google sign-in.
        let is_native_browser = !resolved.packaged_aumid
            && (is_browser_executable(&resolved.primary_identity)
                || is_browser_executable(&resolved.launch_path));
        if is_native_browser {
            return launch_native_browser(
                &resolved.launch_path,
                &target_args,
                &proxy_url,
                identities,
                existing_pids,
            );
        }

        let args = build_proxylane_cli_args(
            &resolved.launch_spec,
            resolved.packaged_aumid,
            &event_name,
            &target_args,
        );

        if self.active_port.is_some_and(|old| old != mixed_port) {
            self.stop();
        }

        let host_alive = self
            .host
            .as_ref()
            .is_some_and(|host| matches!(host.wait(Duration::ZERO), Ok(false)));

        if !host_alive {
            self.stop();
            let runtime_exe = stage_runtime(data_dir, mixed_port)?;
            let host =
                JobProcess::spawn_agent_launcher(&runtime_exe, &args, &proxy_url, NO_PROXY_LIST)?;
            let result = wait_for_target(&host, None, &ready, &identities, &existing_pids);
            match result {
                Ok((pid, process)) => {
                    self.host = Some(host);
                    self.runtime_exe = Some(runtime_exe);
                    self.active_port = Some(mixed_port);
                    Ok(AgentProcess {
                        tracked: Mutex::new((pid, Arc::new(process))),
                        identities,
                        baseline_pids: existing_pids,
                    })
                }
                Err(err) => {
                    let _ = host.terminate();
                    Err(err)
                }
            }
        } else {
            let runtime_exe = match &self.runtime_exe {
                Some(path) if path.is_file() => path.clone(),
                _ => {
                    let path = stage_runtime(data_dir, mixed_port)?;
                    self.runtime_exe = Some(path.clone());
                    self.active_port = Some(mixed_port);
                    path
                }
            };
            let mut dispatcher_cmd = Command::new(&runtime_exe);
            dispatcher_cmd
                .args(&args)
                .env_remove("ALL_PROXY")
                .env_remove("all_proxy")
                .env("HTTP_PROXY", &proxy_url)
                .env("HTTPS_PROXY", &proxy_url)
                .env("NO_PROXY", NO_PROXY_LIST)
                .creation_flags(CREATE_NO_WINDOW);
            let mut dispatcher = dispatcher_cmd.spawn()?;
            let host = self.host.as_ref().expect("host checked alive");
            let result = wait_for_target(
                host,
                Some(&mut dispatcher),
                &ready,
                &identities,
                &existing_pids,
            );
            if result.is_err() {
                let _ = dispatcher.kill();
                let _ = dispatcher.wait();
                if self
                    .host
                    .as_ref()
                    .is_some_and(|h| !matches!(h.wait(Duration::ZERO), Ok(false)))
                {
                    self.host = None;
                }
            } else if dispatcher.try_wait().ok().flatten().is_none() {
                // Reap the short-lived CLI forwarder asynchronously without leaking handles.
                let _ = thread::Builder::new()
                    .name("proxylane-dispatcher-reaper".into())
                    .spawn(move || {
                        let _ = dispatcher.wait();
                    });
            }
            result.map(|(pid, process)| AgentProcess {
                tracked: Mutex::new((pid, Arc::new(process))),
                identities,
                baseline_pids: existing_pids,
            })
        }
    }

    pub fn stop(&mut self) {
        if let Some(host) = self.host.take() {
            let _ = host.terminate();
            let _ = host.wait(Duration::from_secs(2));
        }
    }
}

impl Drop for ProxyLaneHost {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn close_unmanaged_instances(
    agent: &AgentConfig,
    managed_pids: &HashSet<u32>,
    force: bool,
) -> io::Result<()> {
    let resolved = resolve_launch_target(agent)?;
    let identities = resolved.all_identities();
    let unmanaged: Vec<u32> = find_running_by_identities(&identities)?
        .into_iter()
        .filter(|pid| !managed_pids.contains(pid))
        .collect();
    if unmanaged.is_empty() {
        return Ok(());
    }

    let tree = collect_process_tree_pids(&unmanaged);
    windows_job::request_graceful_close_pids(&tree);

    let grace_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < grace_deadline {
        let remaining: Vec<u32> = find_running_by_identities(&identities)?
            .into_iter()
            .filter(|pid| !managed_pids.contains(pid))
            .collect();
        if remaining.is_empty() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(120));
    }

    if !force {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!(
                "「{}」尚未退出（可能存在未保存内容确认框），请先在应用内处理，或选择「强制关闭并代理重启」。",
                agent.name
            ),
        ));
    }

    let remaining: Vec<u32> = find_running_by_identities(&identities)?
        .into_iter()
        .filter(|pid| !managed_pids.contains(pid))
        .collect();
    for pid in remaining {
        terminate_process_tree(pid);
    }

    let force_deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < force_deadline {
        let still: Vec<u32> = find_running_by_identities(&identities)?
            .into_iter()
            .filter(|pid| !managed_pids.contains(pid))
            .collect();
        if still.is_empty() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(80));
    }

    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        format!("无法结束已有「{}」进程，请检查是否有管理员权限进程在运行。", agent.name),
    ))
}

fn launch_native_browser(
    launch_path: &Path,
    target_args: &[OsString],
    proxy_url: &str,
    identities: Vec<PathBuf>,
    existing_pids: HashSet<u32>,
) -> io::Result<AgentProcess> {
    let mut cmd = Command::new(launch_path);
    cmd.args(target_args)
        .env_remove("ALL_PROXY")
        .env_remove("all_proxy")
        .env("HTTP_PROXY", proxy_url)
        .env("HTTPS_PROXY", proxy_url)
        .env("NO_PROXY", NO_PROXY_LIST);
    let child = cmd.spawn()?;
    let child_pid = child.id();

    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            child_pid,
        )
    };
    if !handle.is_null() {
        let owned = unsafe { OwnedHandle::from_raw_handle(handle) };
        if matches!(wait_for(&owned, 0), Ok(false)) {
            return Ok(AgentProcess {
                tracked: Mutex::new((child_pid, Arc::new(owned))),
                identities,
                baseline_pids: existing_pids,
            });
        }
    }

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Some((pid, process)) = find_root_candidate(0, &identities, &existing_pids)? {
            return Ok(AgentProcess {
                tracked: Mutex::new((pid, Arc::new(process))),
                identities,
                baseline_pids: existing_pids,
            });
        }
        thread::sleep(Duration::from_millis(50));
    }

    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "浏览器已启动，但未能跟踪到新进程（可能复用了已有直连窗口）。请先关闭已有浏览器窗口后再试。",
    ))
}

fn build_proxylane_cli_args(
    launch_spec: &OsString,
    packaged_aumid: bool,
    event_name: &str,
    target_args: &[OsString],
) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("--auto"),
        "--profile".into(),
        PROFILE.into(),
    ];
    if packaged_aumid {
        args.push("--packaged".into());
    }
    args.push("--run".into());
    args.push(launch_spec.clone());
    if !packaged_aumid {
        args.push("--literal-arguments".into());
    }
    args.push("--bootstrap-event".into());
    args.push(event_name.into());
    if !packaged_aumid || !target_args.is_empty() {
        args.push("--".into());
        args.extend(target_args.iter().cloned());
    }
    args
}

fn wait_for_target(
    host: &JobProcess,
    mut dispatcher: Option<&mut Child>,
    ready: &OwnedHandle,
    identities: &[PathBuf],
    existing_pids: &HashSet<u32>,
) -> io::Result<(u32, OwnedHandle)> {
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut dispatched = false;
    loop {
        if let Some(child) = dispatcher.as_deref_mut() {
            if !dispatched {
                if let Some(status) = child.try_wait()? {
                    if status.success() {
                        dispatched = true;
                    } else {
                        let code = status.code().unwrap_or(-1);
                        return Err(io::Error::other(format!(
                            "ProxyLane 派发目标应用失败（退出码 {code}）。"
                        )));
                    }
                }
            }
        }

        let acknowledged = wait_for(ready, 50)? || dispatched;
        if acknowledged {
            if let Some(found) = find_root_candidate(host.id(), identities, existing_pids)? {
                return Ok(found);
            }
        }

        if host.wait(Duration::ZERO)? {
            let code = host.exit_code()?;
            return Err(io::Error::other(format!(
                "ProxyLane 宿主进程已退出（退出码 {code}）。"
            )));
        }

        if Instant::now() >= deadline {
            let detail = if acknowledged {
                "ProxyLane 已启动目标，但未能跟踪到新进程。请检查目标是否为需要提权的应用或复用了已有进程。"
            } else {
                "等待 ProxyLane 确认启动超时。"
            };
            return Err(io::Error::new(io::ErrorKind::TimedOut, detail));
        }

        if acknowledged {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

fn wait_for(handle: &OwnedHandle, milliseconds: u32) -> io::Result<bool> {
    match unsafe { WaitForSingleObject(handle.as_raw_handle(), milliseconds) } {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        _ => Err(io::Error::last_os_error()),
    }
}

pub(crate) fn resolve_launch_target(agent: &AgentConfig) -> io::Result<ResolvedTarget> {
    let resolved_uwp = if agent.is_uwp && !agent.uwp_package_name.is_empty() {
        uwp_helper::resolve_package(&agent.uwp_package_name)
    } else {
        None
    };

    let configured_path = Path::new(&agent.exe_path);
    let gemini_target = agent_detect::resolve_gemini_launcher(configured_path);
    let launch_path = if let Some(target) = gemini_target {
        target
    } else if !agent.exe_path.is_empty() && agents::executable(&agent.exe_path).is_ok() {
        configured_path.to_path_buf()
    } else if let Some(pkg) = &resolved_uwp {
        agents::executable(&pkg.launch_path)?.to_path_buf()
    } else {
        agents::executable(&agent.exe_path)?.to_path_buf()
    };

    let alias_info = uwp_helper::resolve_app_exec_alias(&launch_path);

    let primary_identity = if let Some(alias) = &alias_info {
        fs::canonicalize(&alias.executable_path)?
    } else if let Ok(canonical) = fs::canonicalize(&launch_path) {
        canonical
    } else if let Some(pkg) = &resolved_uwp {
        fs::canonicalize(&pkg.executable_path)?
    } else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "无法解析 Agent 的可执行文件路径。",
        ));
    };

    let mut fallback_identities = Vec::new();
    // Map Squirrel top-level launcher stub (e.g. AnthropicClaude\claude.exe) to app-x.y.z\claude.exe
    if let Some(squirrel_app) = agent_detect::resolve_squirrel_versioned_exe(&primary_identity) {
        if let Ok(canon) = fs::canonicalize(squirrel_app) {
            fallback_identities.push(canon);
        }
    }
    // Map wt.exe wrapper stub to the actual resident WindowsTerminal.exe process
    if primary_identity
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("wt.exe"))
    {
        for pkg in uwp_helper::list_installed_packages() {
            if pkg
                .package_family_name
                .to_ascii_lowercase()
                .starts_with("microsoft.windowsterminal_")
            {
                if let Ok(canon) = fs::canonicalize(&pkg.executable_path) {
                    fallback_identities.push(canon);
                }
            }
        }
    }

    let resolved_aumid = if agent.is_uwp || alias_info.is_some() {
        let candidate = if !agent.uwp_aumid.trim().is_empty() {
            Some(agent.uwp_aumid.trim().to_owned())
        } else if let Some(alias) = &alias_info {
            (!alias.aumid.is_empty()).then(|| alias.aumid.clone())
        } else if let Some(pkg) = &resolved_uwp {
            (!pkg.aumid.is_empty()).then(|| pkg.aumid.clone())
        } else {
            None
        };
        candidate.filter(|id| uwp_helper::validate_aumid(id).is_ok())
    } else {
        None
    };

    let (launch_spec, packaged_aumid) = if let Some(aumid) = resolved_aumid {
        (OsString::from(aumid), true)
    } else {
        (launch_path.as_os_str().to_owned(), false)
    };

    Ok(ResolvedTarget {
        launch_spec,
        packaged_aumid,
        launch_path,
        primary_identity,
        fallback_identities,
    })
}

pub fn is_browser_executable(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    matches!(
        name.to_ascii_lowercase().as_str(),
        "chrome.exe" | "msedge.exe" | "brave.exe"
    )
}

pub fn uses_isolated_browser_profile(agent: &AgentConfig, identity: &Path) -> bool {
    if has_user_data_dir_arg(&agent.args) {
        return true;
    }
    let is_browser =
        is_browser_executable(identity) || is_browser_executable(Path::new(&agent.exe_path));
    is_browser && agent.isolated_profile.unwrap_or(false)
}

fn has_user_data_dir_arg(args: &[String]) -> bool {
    args.iter().any(|arg| {
        let lower = arg.to_ascii_lowercase();
        lower == "--user-data-dir" || lower.starts_with("--user-data-dir=")
    })
}

fn has_quic_override(args: &[String]) -> bool {
    args.iter().any(|arg| {
        let lower = arg.to_ascii_lowercase();
        lower == "--disable-quic" || lower == "--enable-quic"
    })
}

fn is_gemini_executable(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("gemini.exe"))
}

fn is_multi_instance_shell(identity: &Path) -> bool {
    let Some(name) = identity.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    matches!(
        name.to_ascii_lowercase().as_str(),
        "powershell.exe" | "pwsh.exe" | "cmd.exe" | "wt.exe" | "windowsterminal.exe"
    )
}

fn is_chromium_based(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    // Gemini refuses to start with Chromium proxy overrides. It uses the
    // ProxyLane hook and the same environment as other non-Chromium targets.
    matches!(
        name.to_ascii_lowercase().as_str(),
        "antigravity.exe"
            | "chrome.exe"
            | "msedge.exe"
            | "brave.exe"
            | "code.exe"
            | "cursor.exe"
            | "windsurf.exe"
            | "trae.exe"
            | "trae cn.exe"
            | "kiro.exe"
            | "claude.exe"
            | "chatgpt.exe"
            | "chatgpt-desktop.exe"
    )
}

fn build_target_args(
    target: &Path,
    target_identity: &Path,
    configured: &[String],
    proxy_url: &str,
    isolated_user_data_dir: Option<&Path>,
) -> Vec<OsString> {
    let mut args = Vec::new();
    if is_chromium_based(target) || is_chromium_based(target_identity) {
        let has_proxy_override = configured.iter().any(|arg| {
            let lower = arg.to_ascii_lowercase();
            lower == "--no-proxy-server"
                || lower == "--proxy-auto-detect"
                || lower == "--proxy-server"
                || lower.starts_with("--proxy-server=")
                || lower == "--proxy-pac-url"
                || lower.starts_with("--proxy-pac-url=")
        });
        let has_bypass_override = configured.iter().any(|arg| {
            let lower = arg.to_ascii_lowercase();
            lower == "--proxy-bypass-list" || lower.starts_with("--proxy-bypass-list=")
        });
        if !has_proxy_override {
            args.push(OsString::from(format!("--proxy-server={proxy_url}")));
            if !has_bypass_override {
                args.push(OsString::from(format!(
                    "--proxy-bypass-list={CHROMIUM_BYPASS_LIST}"
                )));
            }
        }
        if (is_browser_executable(target) || is_browser_executable(target_identity))
            && !has_quic_override(configured)
        {
            args.push(OsString::from("--disable-quic"));
        }
        if let Some(dir) = isolated_user_data_dir {
            args.push(OsString::from(format!(
                "--user-data-dir={}",
                dir.display()
            )));
            if !configured
                .iter()
                .any(|a| a.eq_ignore_ascii_case("--no-first-run"))
            {
                args.push(OsString::from("--no-first-run"));
            }
            if !configured
                .iter()
                .any(|a| a.eq_ignore_ascii_case("--no-default-browser-check"))
            {
                args.push(OsString::from("--no-default-browser-check"));
            }
        }
    } else if (is_gemini_executable(target) || is_gemini_executable(target_identity))
        && !has_quic_override(configured)
    {
        // Gemini rejects Chromium proxy flags (--proxy-server) but allows --disable-quic,
        // preventing UDP/443 QUIC stalls when proxied through ProxyLane.
        args.push(OsString::from("--disable-quic"));
    }
    args.extend(configured.iter().map(OsString::from));
    args
}

pub(crate) fn find_running_by_identities(expected: &[PathBuf]) -> io::Result<Vec<u32>> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut pids = Vec::new();
    let current_pid = std::process::id();
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while more != 0 {
        if entry.th32ProcessID != 0 && entry.th32ProcessID != current_pid {
            if open_matching_any_image(entry.th32ProcessID, expected)?.is_some() {
                pids.push(entry.th32ProcessID);
            }
        }
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    Ok(pids)
}

struct CandidateProcess {
    pid: u32,
    ppid: u32,
    creation_time: u64,
    identity_rank: usize,
    handle: OwnedHandle,
}

/// Selects the root/main application process among newly spawned processes rather than
/// accidentally latching onto an Electron/Chromium child helper process (`GPU`, `NetworkService`, `Renderer`).
fn find_root_candidate(
    host_pid: u32,
    identities: &[PathBuf],
    existing_pids: &HashSet<u32>,
) -> io::Result<Option<(u32, OwnedHandle)>> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };

    let current_pid = std::process::id();
    let mut candidates: Vec<CandidateProcess> = Vec::new();
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while more != 0 {
        let pid = entry.th32ProcessID;
        if pid != 0 && pid != current_pid && pid != host_pid && !existing_pids.contains(&pid) {
            if let Some((handle, rank)) = open_matching_any_image(pid, identities)? {
                let creation_time = process_creation_time(&handle).unwrap_or(u64::MAX);
                candidates.push(CandidateProcess {
                    pid,
                    ppid: entry.th32ParentProcessID,
                    creation_time,
                    identity_rank: rank,
                    handle,
                });
            }
        }
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }

    if candidates.is_empty() {
        return Ok(None);
    }

    let candidate_pids: HashSet<u32> = candidates.iter().map(|c| c.pid).collect();
    // Prefer root processes whose parent is NOT another newly spawned candidate in this batch.
    candidates.sort_by_key(|c| {
        let is_child_of_candidate = candidate_pids.contains(&c.ppid);
        let not_direct_host_child = !(host_pid != 0 && c.ppid == host_pid);
        (
            is_child_of_candidate,
            not_direct_host_child,
            c.identity_rank,
            c.creation_time,
            c.pid,
        )
    });

    let best = candidates.into_iter().next().unwrap();
    Ok(Some((best.pid, best.handle)))
}

fn process_creation_time(handle: &OwnedHandle) -> Option<u64> {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    let ok = unsafe {
        GetProcessTimes(
            handle.as_raw_handle(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    };
    if ok == 0 {
        None
    } else {
        Some(((creation.dwHighDateTime as u64) << 32) | (creation.dwLowDateTime as u64))
    }
}

fn open_matching_any_image(
    pid: u32,
    expected_list: &[PathBuf],
) -> io::Result<Option<(OwnedHandle, usize)>> {
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        )
    };
    if handle.is_null() {
        return Ok(None);
    }
    let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
    if wait_for(&handle, 0)? {
        return Ok(None);
    }
    let mut path = vec![0u16; 32768];
    let mut length = path.len() as u32;
    if unsafe {
        QueryFullProcessImageNameW(handle.as_raw_handle(), 0, path.as_mut_ptr(), &mut length)
    } == 0
    {
        return Ok(None);
    }
    let path = PathBuf::from(OsString::from_wide(&path[..length as usize]));
    let Ok(canonical) = fs::canonicalize(path) else {
        return Ok(None);
    };
    for (idx, expected) in expected_list.iter().enumerate() {
        if canonical
            .as_os_str()
            .eq_ignore_ascii_case(expected.as_os_str())
        {
            return Ok(Some((handle, idx)));
        }
    }
    Ok(None)
}

fn query_process_image_path(pid: u32) -> Option<PathBuf> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut path = vec![0u16; 32768];
    let mut length = path.len() as u32;
    if unsafe {
        QueryFullProcessImageNameW(handle.as_raw_handle(), 0, path.as_mut_ptr(), &mut length)
    } == 0
    {
        return None;
    }
    let raw = PathBuf::from(OsString::from_wide(&path[..length as usize]));
    fs::canonicalize(&raw).ok().or(Some(raw))
}

fn collect_process_tree_pids(roots: &[u32]) -> HashSet<u32> {
    let mut seen: HashSet<u32> = roots.iter().copied().filter(|&p| p != 0).collect();
    if seen.is_empty() {
        return seen;
    }
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return seen;
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let mut entries = Vec::new();
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while more != 0 {
        entries.push((entry.th32ProcessID, entry.th32ParentProcessID));
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    let mut queue: Vec<u32> = seen.iter().copied().collect();
    let mut idx = 0;
    while idx < queue.len() {
        let parent = queue[idx];
        idx += 1;
        for &(pid, ppid) in &entries {
            if pid != 0 && ppid == parent && seen.insert(pid) {
                queue.push(pid);
            }
        }
    }
    seen
}

fn terminate_process_tree(root_pid: u32) {
    if root_pid == 0 {
        return;
    }
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        terminate_pid(root_pid);
        return;
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let mut entries = Vec::new();
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while more != 0 {
        entries.push((entry.th32ProcessID, entry.th32ParentProcessID));
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    let mut tree = vec![root_pid];
    let mut seen = HashSet::from([root_pid]);
    let mut idx = 0;
    while idx < tree.len() {
        let parent = tree[idx];
        idx += 1;
        for &(pid, ppid) in &entries {
            if ppid == parent && seen.insert(pid) {
                tree.push(pid);
            }
        }
    }
    // Terminate children first, then the root process.
    for &pid in tree.iter().rev() {
        terminate_pid(pid);
    }
}

fn terminate_pid(pid: u32) {
    let handle = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
    if !handle.is_null() {
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        unsafe {
            TerminateProcess(handle.as_raw_handle(), 1);
        }
    }
}

fn stage_runtime(data_dir: &Path, mixed_port: u16) -> io::Result<PathBuf> {
    let installed = env::current_exe()?.with_file_name("proxylane.exe");
    let development = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("binaries")
        .join(format!("proxylane-{}.exe", env!("APP_TARGET")));
    let binary = if installed.is_file() {
        installed
    } else if cfg!(debug_assertions) && development.is_file() {
        development
    } else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "缺少 ProxyLane sidecar，请按 binaries/README.md 放置 EXE 和 Hook DLL。",
        ));
    };
    let root = binary.parent().expect("sidecar has a directory");
    let mut modules = vec!["ProxyLaneHook32.dll", "ProxyLaneHook64.dll"];
    if cfg!(target_arch = "aarch64") {
        modules.push("ProxyLaneHookARM64.dll");
    }
    let storage = data_dir.join("proxylane");
    let runtime = storage.join(RUNTIME_DIR);
    fs::create_dir_all(&runtime)?;
    cleanup_legacy_launch_dirs(&storage);

    let dest_exe = runtime.join(NATIVE_EXE);
    sync_file_if_changed(&binary, &dest_exe)?;
    for module in modules {
        let src = root.join(module);
        let dst = runtime.join(module);
        sync_file_if_changed(&src, &dst).map_err(|err| {
            io::Error::new(
                err.kind(),
                format!("无法加载 ProxyLane 组件 {module}：{err}"),
            )
        })?;
    }
    fs::write(runtime.join("portable.flag"), b"")?;
    fs::write(runtime.join("ProxyLane.ini"), profile(mixed_port))?;
    Ok(dest_exe)
}

fn sync_file_if_changed(src: &Path, dst: &Path) -> io::Result<()> {
    let src_meta = fs::metadata(src)?;
    if let Ok(dst_meta) = fs::metadata(dst) {
        if src_meta.len() == dst_meta.len()
            && src_meta.modified().ok() == dst_meta.modified().ok()
        {
            return Ok(());
        }
    }
    match fs::copy(src, dst) {
        Ok(_) => Ok(()),
        // If an older target process still holds the hook DLL open, keep using the existing copy
        // when it already has the same size.
        Err(_) if dst.is_file() && fs::metadata(dst).is_ok_and(|m| m.len() == src_meta.len()) => {
            Ok(())
        }
        Err(err) => Err(err),
    }
}

fn cleanup_legacy_launch_dirs(storage: &Path) {
    let Ok(entries) = fs::read_dir(storage) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir()
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("launch-"))
        {
            let _ = fs::remove_dir_all(path);
        }
    }
}

fn profile(mixed_port: u16) -> Vec<u8> {
    let settings = format!(
        "[options]\r\nlastselected={PROFILE}\r\nDecryptHTTPS=0\r\nDecryptQUIC=0\r\n\
        [proxy_{PROFILE}]\r\nType=SOCKS5\r\nHost=127.0.0.1\r\nPort={mixed_port}\r\n\
        HookChildProcess=1\r\nHookTCP=1\r\nHookUDP=1\r\nBlockUDP=0\r\ndnsOpt=1\r\n",
    );
    [0xfeff]
        .into_iter()
        .chain(settings.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_loopback_socks_remote_dns_and_configured_port() {
        let bytes = profile(17890);
        let wide: Vec<_> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|chunk| u16::from_le_bytes(*chunk))
            .collect();
        assert_eq!(wide[0], 0xfeff);
        let text = String::from_utf16(&wide[1..]).unwrap();
        assert!(text.contains("Type=SOCKS5\r\nHost=127.0.0.1\r\nPort=17890"));
        assert!(text.contains("dnsOpt=1"));
        assert!(text.contains("HookChildProcess=1"));
    }

    #[test]
    fn builds_packaged_aumid_command_for_uwp_targets() {
        let args = build_proxylane_cli_args(
            &OsString::from("OpenAI.Codex_2p2nqsd0c76g0!App"),
            true,
            r"Local\Evt",
            &[],
        );
        assert_eq!(
            args,
            vec![
                OsString::from("--auto"),
                OsString::from("--profile"),
                OsString::from("AgentProxyHub"),
                OsString::from("--packaged"),
                OsString::from("--run"),
                OsString::from("OpenAI.Codex_2p2nqsd0c76g0!App"),
                OsString::from("--bootstrap-event"),
                OsString::from(r"Local\Evt"),
            ]
        );
    }

    #[test]
    fn shell_executables_allow_multiple_instances_while_gui_apps_do_not() {
        assert!(is_multi_instance_shell(Path::new(
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"
        )));
        assert!(is_multi_instance_shell(Path::new(
            r"C:\Program Files\PowerShell\7\pwsh.exe"
        )));
        assert!(!is_multi_instance_shell(Path::new(
            r"C:\Program Files\WindowsApps\OpenAI.Codex\app\ChatGPT.exe"
        )));
        assert!(!is_multi_instance_shell(Path::new(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe"
        )));
    }

    #[test]
    fn injects_chromium_proxy_and_isolated_browser_profile_flags() {
        let chrome = Path::new(r"C:\Program Files\Google\Chrome\Application\chrome.exe");
        let profile_dir = Path::new(r"C:\Data\browser-profiles\google-chrome");
        let args = build_target_args(
            chrome,
            chrome,
            &[],
            "http://127.0.0.1:10818",
            Some(profile_dir),
        );
        assert_eq!(
            args,
            vec![
                OsString::from("--proxy-server=http://127.0.0.1:10818"),
                OsString::from(format!("--proxy-bypass-list={CHROMIUM_BYPASS_LIST}")),
                OsString::from("--disable-quic"),
                OsString::from(r"--user-data-dir=C:\Data\browser-profiles\google-chrome"),
                OsString::from("--no-first-run"),
                OsString::from("--no-default-browser-check"),
            ]
        );

        let agy = Path::new(r"C:\Users\Test\AppData\Local\Programs\antigravity\Antigravity.exe");
        let agy_args = build_target_args(
            agy,
            agy,
            &["--disable-quic".into()],
            "http://127.0.0.1:10818",
            None,
        );
        assert_eq!(
            agy_args,
            vec![
                OsString::from("--proxy-server=http://127.0.0.1:10818"),
                OsString::from(format!("--proxy-bypass-list={CHROMIUM_BYPASS_LIST}")),
                OsString::from("--disable-quic"),
            ]
        );
    }

    #[test]
    fn gemini_uses_proxylane_with_disable_quic_and_without_proxy_switches() {
        let launcher = Path::new(r"C:\Users\Test\AppData\Local\Google\Gemini\Gemini.exe");
        let app = Path::new(r"C:\Users\Test\AppData\Local\Google\Gemini\app-1.26.0\Gemini.exe");
        for path in [launcher, app] {
            assert_eq!(
                build_target_args(path, path, &[], "http://127.0.0.1:10818", None),
                vec![OsString::from("--disable-quic")]
            );
            assert_eq!(
                build_target_args(
                    path,
                    path,
                    &["--enable-quic".into()],
                    "http://127.0.0.1:10818",
                    None,
                ),
                vec![OsString::from("--enable-quic")]
            );
        }
    }

    #[test]
    fn browser_isolated_profile_defaults_to_false_unless_enabled_or_explicit_arg() {
        let chrome = Path::new(r"C:\Program Files\Google\Chrome\Application\chrome.exe");
        let mut agent = AgentConfig {
            id: "google-chrome".into(),
            name: "Google Chrome".into(),
            exe_path: chrome.to_string_lossy().into_owned(),
            args: Vec::new(),
            proxy_children: true,
            is_uwp: false,
            uwp_package_name: String::new(),
            uwp_aumid: String::new(),
            isolated_profile: None,
        };
        assert!(!uses_isolated_browser_profile(&agent, chrome));

        agent.isolated_profile = Some(true);
        assert!(uses_isolated_browser_profile(&agent, chrome));

        agent.isolated_profile = Some(false);
        agent.args = vec![r"--user-data-dir=C:\Custom".into()];
        assert!(uses_isolated_browser_profile(&agent, chrome));
    }
}
