use super::targets::resolve_launch_target;
use crate::{adapters::windows::job as windows_job, application::agents::AgentConfig};
use aph_rules::agents::launch::LaunchMode;
use std::{
    collections::HashSet,
    ffi::OsString,
    fs, io,
    mem::size_of,
    os::windows::ffi::OsStringExt,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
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
            GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
            WaitForSingleObject, INFINITE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            PROCESS_TERMINATE,
        },
    },
};

pub(crate) const NO_PROXY_LIST: &str = "localhost,127.0.0.1,::1";

#[derive(Clone, Copy)]
pub struct LaunchInfo {
    pub instance_id: u64,
    pub launch_port: u16,
    pub mode: LaunchMode,
    pub proxy_override: bool,
}

pub struct AgentProcess {
    pub launch: LaunchInfo,
    pub(in crate::adapters) tracked: Mutex<(u32, Arc<OwnedHandle>)>,
    pub(in crate::adapters) identities: Vec<PathBuf>,
    pub(in crate::adapters) baseline_pids: HashSet<u32>,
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

/// A confirmation is valid only for the images and process lifetimes actually shown.
#[derive(Clone, Debug)]
pub(crate) struct Conflict {
    identities: Vec<PathBuf>,
    pub(in crate::adapters) instances: Vec<(u32, u64)>,
}
impl std::fmt::Display for Conflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let pids = self
            .instances
            .iter()
            .map(|(pid, _)| pid.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        write!(
            f,
            "检测到未托管的运行实例（PID: {pids}）。请先保存工作，再确认关闭旧实例并通过代理重启。"
        )
    }
}
impl std::error::Error for Conflict {}
impl Conflict {
    pub(in crate::adapters) fn capture(
        identities: &[PathBuf],
        managed: &HashSet<u32>,
    ) -> io::Result<Self> {
        let mut instances = Vec::new();
        for pid in find_running_by_identities(identities)? {
            if managed.contains(&pid) {
                continue;
            }
            if let Some((handle, _)) = open_matching_any_image(pid, identities)? {
                let created = process_creation_time(&handle)
                    .ok_or_else(|| io::Error::other("无法核实进程身份"))?;
                instances.push((pid, created));
            }
        }
        Ok(Self {
            identities: identities.to_vec(),
            instances,
        })
    }

    fn permits(&self, now: &Self) -> bool {
        self.identities == now.identities
            && now
                .instances
                .iter()
                .all(|item| self.instances.contains(item))
    }

    fn verify(&self, identities: &[PathBuf], managed: &HashSet<u32>) -> io::Result<Vec<u32>> {
        let now = Self::capture(identities, managed)?;
        if !self.permits(&now) {
            return Err(io::Error::other("目标进程已变更，请重新启动并确认。"));
        }
        Ok(now.instances.into_iter().map(|(pid, _)| pid).collect())
    }
}

#[derive(Debug)]
pub(crate) struct TakeoverTimeout;
impl std::fmt::Display for TakeoverTimeout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("应用尚未退出，请先保存工作，或选择强制关闭并代理重启。")
    }
}
impl std::error::Error for TakeoverTimeout {}

pub fn close_unmanaged_instances(
    expected: &Conflict,
    agent: &AgentConfig,
    managed_pids: &HashSet<u32>,
    force: bool,
) -> io::Result<()> {
    let resolved = resolve_launch_target(agent)?;
    let identities = resolved.all_identities();
    let unmanaged = expected.verify(&identities, managed_pids)?;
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
        return Err(io::Error::new(io::ErrorKind::TimedOut, TakeoverTimeout));
    }

    let remaining = expected.verify(&identities, managed_pids)?;
    for pid in remaining {
        if expected.verify(&identities, managed_pids)?.contains(&pid) {
            terminate_process_tree(pid);
        }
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
        format!(
            "无法结束已有「{}」进程，请检查是否有管理员权限进程在运行。",
            agent.name
        ),
    ))
}

pub(in crate::adapters) fn launch_native_browser(
    launch: LaunchInfo,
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
                launch,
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
                launch,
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

pub(in crate::adapters) fn wait_for(handle: &OwnedHandle, milliseconds: u32) -> io::Result<bool> {
    match unsafe { WaitForSingleObject(handle.as_raw_handle(), milliseconds) } {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        _ => Err(io::Error::last_os_error()),
    }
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
pub(in crate::adapters) fn find_root_candidate(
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reused_pid_or_new_instance_invalidates_confirmation() {
        let original = Conflict {
            identities: vec!["app".into()],
            instances: vec![(7, 100), (8, 101)],
        };
        let mut now = original.clone();
        now.instances.pop();
        assert!(original.permits(&now));
        now.instances[0].1 = 102;
        assert!(!original.permits(&now));
        now.instances = vec![(9, 100)];
        assert!(!original.permits(&now));
    }

    // Only the private copy launched by the test below waits.
    #[test]
    fn fixture_child() {
        if std::env::var_os("APH_PRIVATE_WAIT").is_some() {
            thread::sleep(Duration::from_secs(15));
        }
    }

    #[test]
    #[ignore = "uses a temporary copy of this test runner as an isolated Windows client"]
    fn isolated_confirmation_does_not_follow_a_replacement() {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        let temp = tempfile::tempdir().unwrap();
        let image = temp.path().join("fixture-client.exe");
        fs::copy(std::env::current_exe().unwrap(), &image).unwrap();
        let agent = AgentConfig {
            id: "private".into(),
            name: "Fixture".into(),
            exe_path: image.to_string_lossy().into_owned(),
            args: vec![],
            proxy_children: true,
            is_uwp: false,
            uwp_package_name: String::new(),
            uwp_aumid: String::new(),
            isolated_profile: None,
        };
        let identities = resolve_launch_target(&agent).unwrap().all_identities();
        let launch = || {
            Command::new(&image)
                .args([
                    "--exact",
                    "adapters::windows::processes::tests::fixture_child",
                ])
                .env("APH_PRIVATE_WAIT", "1")
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .unwrap()
        };
        let mut first = launch();
        let managed = HashSet::new();
        let conflict = Conflict::capture(&identities, &managed).unwrap();
        assert_eq!(conflict.instances.len(), 1);
        assert_eq!(conflict.instances[0].0, first.id());
        assert!(first.try_wait().unwrap().is_none());
        let error = close_unmanaged_instances(&conflict, &agent, &managed, false).unwrap_err();
        assert!(error.get_ref().is_some_and(|e| e.is::<TakeoverTimeout>()));
        assert!(first.try_wait().unwrap().is_none());
        first.kill().unwrap();
        first.wait().unwrap();
        let mut replacement = launch();
        assert!(conflict.verify(&identities, &managed).is_err());
        assert!(replacement.try_wait().unwrap().is_none());
        replacement.kill().unwrap();
        replacement.wait().unwrap();
        let result = launch_native_browser(
            LaunchInfo {
                instance_id: 1,
                launch_port: 12345,
                mode: LaunchMode::Browser,
                proxy_override: false,
            },
            &image,
            &[
                OsString::from("--exact"),
                OsString::from("adapters::windows::processes::tests::fixture_child"),
            ],
            "http://127.0.0.1:12345",
            identities,
            managed,
        )
        .unwrap();
        result.wait_for_exit();
        assert!(!result.is_running());
    }
}
