use crate::{
    agent_detect,
    agents::{self, AgentConfig},
    config_gen::MIXED_PORT,
    uwp_helper,
    windows_job::JobProcess,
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
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            CreateEventW, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
            WaitForSingleObject, CREATE_NO_WINDOW, INFINITE, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
        },
    },
};

const PROFILE: &str = "AgentProxyHub";
const RUNTIME_DIR: &str = "runtime";
const NO_PROXY_LIST: &str = "localhost,127.0.0.1,::1";
const CHROMIUM_BYPASS_LIST: &str = "localhost;127.0.0.1;[::1];<local>";
#[cfg(target_arch = "aarch64")]
const NATIVE_EXE: &str = "ProxyLaneARM64.exe";
#[cfg(not(target_arch = "aarch64"))]
const NATIVE_EXE: &str = "ProxyLane64.exe";

static LAUNCH_SEQ: AtomicU64 = AtomicU64::new(1);

pub struct AgentProcess {
    pid: u32,
    target: OwnedHandle,
}

impl AgentProcess {
    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn is_running(&self) -> bool {
        matches!(wait_for(&self.target, 0), Ok(false))
    }

    pub fn wait_for_exit(&self) {
        let _ = wait_for(&self.target, INFINITE);
    }

    pub fn kill(&self) -> io::Result<()> {
        terminate_process_tree(self.pid);
        if wait_for(&self.target, 2000)? {
            return Ok(());
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "等待 Agent 退出超时。",
        ))
    }
}

#[derive(Default)]
pub struct ProxyLaneHost {
    host: Option<JobProcess>,
    runtime_exe: Option<PathBuf>,
}

impl ProxyLaneHost {
    pub fn launch_agent(
        &mut self,
        data_dir: &Path,
        agent: &AgentConfig,
    ) -> io::Result<AgentProcess> {
        let (target, target_identity) = resolve_launch_target(agent)?;
        if !is_multi_instance_shell(&target_identity) {
            let running_pids = find_running_by_identity(&target_identity)?;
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
                        "检测到「{}」已在运行（PID: {}），不允许后台重复启动相同应用。请先彻底关闭已运行的实例，再通过 AgentProxyHub 代理启动。",
                        agent.name, pid_list
                    ),
                ));
            }
        }
        let existing_pids: HashSet<u32> = find_running_by_identity(&target_identity)?
            .into_iter()
            .collect();

        let seq = LAUNCH_SEQ.fetch_add(1, Ordering::Relaxed);
        let event_name = format!(r"Local\AgentProxyHub.ProxyLane.{}.{}", std::process::id(), seq);
        let wide_event: Vec<_> = event_name.encode_utf16().chain([0]).collect();
        let ready = unsafe { CreateEventW(null(), 1, 0, wide_event.as_ptr()) };
        if ready.is_null() {
            return Err(io::Error::last_os_error());
        }
        let ready = unsafe { OwnedHandle::from_raw_handle(ready) };

        let proxy_url = format!("http://127.0.0.1:{MIXED_PORT}");
        let mut args = vec![
            OsString::from("--auto"),
            "--profile".into(),
            PROFILE.into(),
            "--run".into(),
            target.as_os_str().to_owned(),
            "--literal-arguments".into(),
            "--bootstrap-event".into(),
            event_name.into(),
            "--".into(),
        ];
        args.extend(build_target_args(
            &target,
            &target_identity,
            &agent.args,
            &proxy_url,
        ));

        let host_alive = self
            .host
            .as_ref()
            .is_some_and(|host| matches!(host.wait(Duration::ZERO), Ok(false)));

        if !host_alive {
            self.stop();
            let runtime_exe = stage_runtime(data_dir)?;
            let host =
                JobProcess::spawn_agent_launcher(&runtime_exe, &args, &proxy_url, NO_PROXY_LIST)?;
            let result = wait_for_target(
                &host,
                None,
                &ready,
                &target_identity,
                &existing_pids,
                agent.is_uwp,
            );
            match result {
                Ok((pid, process)) => {
                    self.host = Some(host);
                    self.runtime_exe = Some(runtime_exe);
                    Ok(AgentProcess {
                        pid,
                        target: process,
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
                    let path = stage_runtime(data_dir)?;
                    self.runtime_exe = Some(path.clone());
                    path
                }
            };
            let mut dispatcher = Command::new(&runtime_exe);
            dispatcher
                .args(&args)
                .env_remove("ALL_PROXY")
                .env_remove("all_proxy")
                .env("HTTP_PROXY", &proxy_url)
                .env("HTTPS_PROXY", &proxy_url)
                .env("NO_PROXY", NO_PROXY_LIST)
                .creation_flags(CREATE_NO_WINDOW);
            let mut dispatcher = dispatcher.spawn()?;
            let host = self.host.as_ref().expect("host checked alive");
            let result = wait_for_target(
                host,
                Some(&mut dispatcher),
                &ready,
                &target_identity,
                &existing_pids,
                agent.is_uwp,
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
            } else {
                // Ensure the short-lived CLI forwarder handle is reaped without blocking long.
                let _ = dispatcher.try_wait();
            }
            result.map(|(pid, process)| AgentProcess {
                pid,
                target: process,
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

fn wait_for_target(
    host: &JobProcess,
    mut dispatcher: Option<&mut Child>,
    ready: &OwnedHandle,
    target_identity: &Path,
    existing_pids: &HashSet<u32>,
    is_uwp: bool,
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
            if let Some(found) = find_target(host, target_identity, existing_pids, is_uwp)? {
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
                "ProxyLane 已启动目标，但未能跟踪到新进程。请检查目标是否为打包应用、需要提权或复用了已有进程。"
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

pub(crate) fn resolve_launch_target(agent: &AgentConfig) -> io::Result<(PathBuf, PathBuf)> {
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

    let identity = if let Some(alias) = uwp_helper::resolve_app_exec_alias(&launch_path) {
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

    Ok((launch_path, identity))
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
    }
    args.extend(configured.iter().map(OsString::from));
    args
}

pub(crate) fn find_running_by_identity(expected: &Path) -> io::Result<Vec<u32>> {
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
            if open_matching_image(entry.th32ProcessID, expected)?.is_some() {
                pids.push(entry.th32ProcessID);
            }
        }
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    Ok(pids)
}

fn find_target(
    host: &JobProcess,
    expected: &Path,
    existing_pids: &HashSet<u32>,
    is_uwp: bool,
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
    let mut in_job_fallback: Option<(u32, OwnedHandle)> = None;
    let mut detached_direct: Option<(u32, OwnedHandle)> = None;
    let mut detached_uwp: Option<(u32, OwnedHandle)> = None;
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while more != 0 {
        let pid = entry.th32ProcessID;
        if pid != 0 && pid != host.id() && !existing_pids.contains(&pid) {
            let direct_child = entry.th32ParentProcessID == host.id();
            if let Some(process) = open_matching_image(pid, expected)? {
                let in_job = host.contains(&process).unwrap_or(false);
                if in_job {
                    if direct_child {
                        return Ok(Some((pid, process)));
                    }
                    if in_job_fallback.is_none() {
                        in_job_fallback = Some((pid, process));
                    }
                } else if direct_child && detached_direct.is_none() {
                    detached_direct = Some((pid, process));
                } else if is_uwp && detached_uwp.is_none() {
                    detached_uwp = Some((pid, process));
                }
            }
        }
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    Ok(in_job_fallback.or(detached_direct).or(detached_uwp))
}

fn open_matching_image(pid: u32, expected: &Path) -> io::Result<Option<OwnedHandle>> {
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
    let matches = fs::canonicalize(path)
        .is_ok_and(|path| path.as_os_str().eq_ignore_ascii_case(expected.as_os_str()));
    Ok(matches.then_some(handle))
}

fn terminate_process_tree(root_pid: u32) {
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

fn stage_runtime(data_dir: &Path) -> io::Result<PathBuf> {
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
    fs::write(runtime.join("ProxyLane.ini"), profile())?;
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

fn profile() -> Vec<u8> {
    let settings = format!(
        "[options]\r\nlastselected={PROFILE}\r\nDecryptHTTPS=0\r\nDecryptQUIC=0\r\n\
        [proxy_{PROFILE}]\r\nType=SOCKS5\r\nHost=127.0.0.1\r\nPort={MIXED_PORT}\r\n\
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
    fn sets_loopback_socks_remote_dns_and_shared_child_hook() {
        let bytes = profile();
        let wide: Vec<_> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|chunk| u16::from_le_bytes(*chunk))
            .collect();
        assert_eq!(wide[0], 0xfeff);
        let text = String::from_utf16(&wide[1..]).unwrap();
        assert!(text.contains(&format!(
            "Type=SOCKS5\r\nHost=127.0.0.1\r\nPort={MIXED_PORT}"
        )));
        assert!(text.contains("dnsOpt=1"));
        assert!(text.contains("HookChildProcess=1"));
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
    fn cleanup_legacy_launch_dirs_preserves_shared_runtime() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("launch-old123");
        let runtime = dir.path().join(RUNTIME_DIR);
        fs::create_dir_all(&legacy).unwrap();
        fs::create_dir_all(&runtime).unwrap();
        fs::write(runtime.join("portable.flag"), b"").unwrap();

        cleanup_legacy_launch_dirs(dir.path());
        assert!(!legacy.exists());
        assert!(runtime.join("portable.flag").is_file());
    }

    #[test]
    fn injects_chromium_proxy_flags_without_overriding_explicit_user_flags() {
        let agy = Path::new(r"C:\Users\Test\AppData\Local\Programs\antigravity\Antigravity.exe");
        let args = build_target_args(agy, agy, &["--disable-quic".into()], "http://127.0.0.1:10818");
        assert_eq!(
            args,
            vec![
                OsString::from("--proxy-server=http://127.0.0.1:10818"),
                OsString::from(format!("--proxy-bypass-list={CHROMIUM_BYPASS_LIST}")),
                OsString::from("--disable-quic"),
            ]
        );

        let custom = build_target_args(
            agy,
            agy,
            &["--no-proxy-server".into()],
            "http://127.0.0.1:10818",
        );
        assert_eq!(custom, vec![OsString::from("--no-proxy-server")]);

        let shell = Path::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
        let shell_args = build_target_args(
            shell,
            shell,
            &["-NoExit".into()],
            "http://127.0.0.1:10818",
        );
        assert_eq!(shell_args, vec![OsString::from("-NoExit")]);
    }

    #[test]
    fn gemini_uses_proxylane_without_chromium_proxy_switches() {
        // The Gemini launcher forwards command-line switches to the desktop app,
        // which refuses to start when it sees Chromium proxy overrides.
        let launcher = Path::new(r"C:\Users\Test\AppData\Local\Google\Gemini\Gemini.exe");
        let app = Path::new(r"C:\Users\Test\AppData\Local\Google\Gemini\app-1.26.0\Gemini.exe");
        for path in [launcher, app] {
            assert!(build_target_args(path, path, &[], "http://127.0.0.1:10818").is_empty());
        }
    }
}
