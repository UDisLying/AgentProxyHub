use crate::{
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
    },
    path::{Path, PathBuf},
    ptr::null,
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;
use windows_sys::Win32::{
    Foundation::{INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            CreateEventW, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
            WaitForSingleObject, INFINITE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            PROCESS_TERMINATE,
        },
    },
};

const PROFILE: &str = "AgentProxyHub";
#[cfg(target_arch = "aarch64")]
const NATIVE_EXE: &str = "ProxyLaneARM64.exe";
#[cfg(not(target_arch = "aarch64"))]
const NATIVE_EXE: &str = "ProxyLane64.exe";

pub struct AgentProcess {
    pid: u32,
    target: OwnedHandle,
    launcher: JobProcess,
    _portable: TempDir,
}

impl AgentProcess {
    pub fn launch(data_dir: &Path, agent: &AgentConfig) -> io::Result<Self> {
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
        let portable = stage_portable(data_dir, agent.proxy_children)?;
        let nonce = portable.path().file_name().expect("temporary folder name");
        let event_name = format!(
            r"Local\AgentProxyHub.ProxyLane.{}.{}",
            std::process::id(),
            nonce.to_string_lossy()
        );
        let wide_event: Vec<_> = event_name.encode_utf16().chain([0]).collect();
        let ready = unsafe { CreateEventW(null(), 1, 0, wide_event.as_ptr()) };
        if ready.is_null() {
            return Err(io::Error::last_os_error());
        }
        let ready = unsafe { OwnedHandle::from_raw_handle(ready) };
        let mut args = vec![
            OsString::from("--auto"),
            "--profile".into(),
            PROFILE.into(),
            "--run".into(),
            target.as_os_str().to_owned(),
            "--wait-exit".into(),
            "--literal-arguments".into(),
            "--bootstrap-event".into(),
            event_name.into(),
            "--".into(),
        ];
        args.extend(agent.args.iter().map(OsString::from));
        let launcher = JobProcess::spawn_agent_launcher(&portable.path().join(NATIVE_EXE), &args)?;
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let acknowledged = wait_for(&ready, 50)?;
            if acknowledged {
                if let Some((pid, process)) =
                    find_target(&launcher, &target_identity, &existing_pids, agent.is_uwp)?
                {
                    return Ok(Self {
                        pid,
                        target: process,
                        launcher,
                        _portable: portable,
                    });
                }
            }
            if launcher.wait(Duration::ZERO)? {
                let code = launcher.exit_code()?;
                return Err(io::Error::other(format!(
                    "ProxyLane 已退出，未能跟踪 Agent（退出码 {code}）。"
                )));
            }
            if Instant::now() >= deadline {
                let detail = if acknowledged {
                    "ProxyLane 已启动目标，但目标未留在托管进程树中。请检查目标是否为打包应用、需要提权或复用了已有进程。"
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

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn is_running(&self) -> bool {
        matches!(wait_for(&self.target, 0), Ok(false))
    }

    pub fn wait_for_exit(&self) {
        let _ = wait_for(&self.target, INFINITE);
        // Allow ProxyLane to finish its own shutdown before cleaning up the job and portable files.
        let _ = self.launcher.wait(Duration::from_secs(2));
        let _ = self.launcher.terminate();
    }

    pub fn kill(&self) -> io::Result<()> {
        self.launcher.terminate()?;
        if wait_for(&self.target, 500)? {
            return Ok(());
        }
        // Packaged (UWP/MSIX) targets break away into Windows' own AppModel job,
        // so terminating the launcher job alone does not terminate the target tree.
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

    let launch_path = if !agent.exe_path.is_empty() && agents::executable(&agent.exe_path).is_ok() {
        PathBuf::from(&agent.exe_path)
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
    launcher: &JobProcess,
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
        if pid != 0 && pid != launcher.id() {
            let direct_child = entry.th32ParentProcessID == launcher.id();
            if let Some(process) = open_matching_image(pid, expected)? {
                let in_job = launcher.contains(&process).unwrap_or(false);
                if in_job {
                    if direct_child {
                        return Ok(Some((pid, process)));
                    }
                    if in_job_fallback.is_none() {
                        in_job_fallback = Some((pid, process));
                    }
                } else if !existing_pids.contains(&pid) {
                    if direct_child && detached_direct.is_none() {
                        detached_direct = Some((pid, process));
                    } else if is_uwp && detached_uwp.is_none() {
                        detached_uwp = Some((pid, process));
                    }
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

fn stage_portable(data_dir: &Path, proxy_children: bool) -> io::Result<TempDir> {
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
    fs::create_dir_all(&storage)?;
    let folder = tempfile::Builder::new()
        .prefix("launch-")
        .tempdir_in(storage)?;
    fs::copy(&binary, folder.path().join(NATIVE_EXE))?;
    for module in modules {
        fs::copy(root.join(module), folder.path().join(module)).map_err(|err| {
            io::Error::new(
                err.kind(),
                format!("无法加载 ProxyLane 组件 {module}：{err}"),
            )
        })?;
    }
    fs::write(folder.path().join("portable.flag"), b"")?;
    fs::write(folder.path().join("ProxyLane.ini"), profile(proxy_children))?;
    Ok(folder)
}

fn profile(proxy_children: bool) -> Vec<u8> {
    let settings = format!(
        "[options]\r\nlastselected={PROFILE}\r\nDecryptHTTPS=0\r\nDecryptQUIC=0\r\n\
        [proxy_{PROFILE}]\r\nType=SOCKS5\r\nHost=127.0.0.1\r\nPort={MIXED_PORT}\r\n\
        HookChildProcess={}\r\nHookTCP=1\r\nHookUDP=1\r\nBlockUDP=0\r\ndnsOpt=1\r\n",
        u8::from(proxy_children),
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
    fn sets_loopback_socks_remote_dns_and_opt_in_children() {
        for inherit in [false, true] {
            let bytes = profile(inherit);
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
            assert!(text.contains(&format!("HookChildProcess={}", u8::from(inherit))));
        }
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
}
