use std::{
    collections::HashSet,
    env,
    ffi::{OsStr, OsString},
    io,
    mem::{size_of, size_of_val},
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::Path,
    process::Command,
    ptr::{null, null_mut},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        Console::{
            AttachConsole, GenerateConsoleCtrlEvent, SetConsoleCtrlHandler, CTRL_BREAK_EVENT,
        },
        JobObjects::{
            CreateJobObjectW, IsProcessInJob, JobObjectExtendedLimitInformation,
            SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
        },
        Threading::{
            CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
            InitializeProcThreadAttributeList, UpdateProcThreadAttribute, WaitForSingleObject,
            CREATE_NEW_CONSOLE, CREATE_UNICODE_ENVIRONMENT, DETACHED_PROCESS,
            EXTENDED_STARTUPINFO_PRESENT, INFINITE, LPPROC_THREAD_ATTRIBUTE_LIST,
            PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_JOB_LIST, STARTF_USESHOWWINDOW,
            STARTUPINFOEXW,
        },
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindow, GetWindowThreadProcessId, PostMessageW, GW_OWNER,
        WM_CLOSE,
    },
};

pub const STOP_HELPER: &str = "--internal-mihomo-stop";

pub struct JobProcess {
    process: OwnedHandle,
    job: OwnedHandle,
    pid: u32,
}

struct AttributeList(LPPROC_THREAD_ATTRIBUTE_LIST);

impl Drop for AttributeList {
    fn drop(&mut self) {
        // The backing allocation outlives the initialized list.
        unsafe { DeleteProcThreadAttributeList(self.0) };
    }
}

fn win32(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

impl JobProcess {
    pub fn spawn(binary: &Path, data_dir: &Path) -> io::Result<Self> {
        let config = data_dir.join("config.yaml");
        // mihomo recognizes CLASH_* environment overrides, including control listeners and scripts.
        let environment = build_environment(
            env::vars_os(),
            |name| !name.to_ascii_uppercase().starts_with("CLASH_"),
            &[],
        );
        let args = [
            OsString::from("-d"),
            data_dir.as_os_str().to_owned(),
            OsString::from("-f"),
            config.into_os_string(),
        ];
        Self::spawn_process(
            binary,
            &args,
            CREATE_NEW_CONSOLE | CREATE_UNICODE_ENVIRONMENT,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            environment.as_ptr().cast(),
        )
    }

    /// Spawns the shared ProxyLane host inside a job that cleans up `ProxyLane64.exe` if
    /// AgentProxyHub crashes, while allowing spawned user IDEs/browsers to silently break away
    /// so an accidental manager crash never kills unsaved user work.
    pub fn spawn_agent_launcher(
        binary: &Path,
        arguments: &[OsString],
        proxy_url: &str,
        no_proxy: &str,
    ) -> io::Result<Self> {
        let environment = build_agent_environment(env::vars_os(), proxy_url, no_proxy);
        Self::spawn_process(
            binary,
            arguments,
            CREATE_UNICODE_ENVIRONMENT,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
            environment.as_ptr().cast(),
        )
    }

    fn spawn_process(
        binary: &Path,
        arguments: &[OsString],
        flags: u32,
        job_limit_flags: u32,
        environment: *const std::ffi::c_void,
    ) -> io::Result<Self> {
        let application: Vec<_> = binary.as_os_str().encode_wide().chain([0]).collect();
        let mut args = command_line(binary.as_os_str(), arguments)?;
        // All job/process handles are non-inheritable and owned by this application.
        unsafe {
            let job = CreateJobObjectW(null(), null());
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = OwnedHandle::from_raw_handle(job);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = job_limit_flags;
            win32(SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of_val(&limits) as u32,
            ))?;

            let mut bytes = 0;
            InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut bytes);
            let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
            let mut jobs: [HANDLE; 1] = [job.as_raw_handle()];
            let list = storage.as_mut_ptr().cast();
            win32(InitializeProcThreadAttributeList(list, 1, 0, &mut bytes))?;
            let attributes = AttributeList(list);
            // The kernel assigns the job as part of CreateProcess, including during forced host exit.
            win32(UpdateProcThreadAttribute(
                attributes.0,
                0,
                PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
                jobs.as_mut_ptr().cast(),
                size_of_val(&jobs),
                null_mut(),
                null_mut(),
            ))?;

            let mut startup = STARTUPINFOEXW::default();
            startup.StartupInfo.cb = size_of_val(&startup) as u32;
            startup.StartupInfo.dwFlags = STARTF_USESHOWWINDOW;
            startup.StartupInfo.wShowWindow = 0; // SW_HIDE
            startup.lpAttributeList = attributes.0;
            let mut info = PROCESS_INFORMATION::default();
            win32(CreateProcessW(
                application.as_ptr(),
                args.as_mut_ptr(),
                null(),
                null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT | flags,
                environment,
                null(),
                &startup.StartupInfo,
                &mut info,
            ))?;
            drop(OwnedHandle::from_raw_handle(info.hThread));
            Ok(Self {
                process: OwnedHandle::from_raw_handle(info.hProcess),
                job,
                pid: info.dwProcessId,
            })
        }
    }

    pub fn id(&self) -> u32 {
        self.pid
    }

    pub fn wait(&self, timeout: Duration) -> io::Result<bool> {
        // Only callers' small, bounded timeouts are passed here.
        match unsafe {
            WaitForSingleObject(self.process.as_raw_handle(), timeout.as_millis() as u32)
        } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }

    pub fn wait_infinite(&self) -> io::Result<()> {
        match unsafe { WaitForSingleObject(self.process.as_raw_handle(), INFINITE) } {
            WAIT_OBJECT_0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    }

    pub fn exit_code(&self) -> io::Result<u32> {
        let mut code = 0;
        win32(unsafe { GetExitCodeProcess(self.process.as_raw_handle(), &mut code) })?;
        Ok(code)
    }

    #[allow(dead_code)]
    pub fn contains(&self, process: &OwnedHandle) -> io::Result<bool> {
        let mut member = 0;
        win32(unsafe {
            IsProcessInJob(
                process.as_raw_handle(),
                self.job.as_raw_handle(),
                &mut member,
            )
        })?;
        Ok(member != 0)
    }

    pub fn terminate(&self) -> io::Result<()> {
        win32(unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) })
    }

    pub fn stop(&self) -> io::Result<()> {
        // A detached helper joins mihomo's private console without changing the desktop host's console.
        // A unit test executable has no desktop helper entry point. Terminate only
        // the test's private job in that case.
        if !cfg!(test) {
            let helper = Command::new(env::current_exe()?)
                .args([STOP_HELPER, &self.pid.to_string()])
                .creation_flags(DETACHED_PROCESS)
                .spawn();
            if helper.is_ok() && self.wait(Duration::from_secs(3))? {
                return Ok(());
            }
        }
        let terminate = self.terminate();
        if self.wait(Duration::from_secs(2))? {
            return Ok(());
        }
        terminate?;
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "等待 mihomo 退出超时。",
        ))
    }
}

struct CloseContext<'a> {
    pids: &'a HashSet<u32>,
    posted: usize,
}

unsafe extern "system" fn enum_close_windows(hwnd: HWND, lparam: LPARAM) -> i32 {
    let ctx = unsafe { &mut *(lparam as *mut CloseContext<'_>) };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == 0 || !ctx.pids.contains(&pid) {
        return 1;
    }
    if !unsafe { GetWindow(hwnd, GW_OWNER) }.is_null() {
        return 1;
    }
    let mut class_buf = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32) };
    if len > 0 {
        let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
        if matches!(class_name.as_str(), "IME" | "MSCTFIME UI") {
            return 1;
        }
    }
    if unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } != 0 {
        ctx.posted += 1;
    }
    1
}

/// Posts `WM_CLOSE` to top-level unowned windows belonging to `pids` so GUI applications
/// can flush state or prompt before exit. Returns how many windows received `WM_CLOSE`.
pub fn request_graceful_close_pids(pids: &HashSet<u32>) -> usize {
    if pids.is_empty() {
        return 0;
    }
    let mut ctx = CloseContext { pids, posted: 0 };
    let ptr = (&mut ctx as *mut CloseContext<'_>) as LPARAM;
    unsafe {
        let _ = EnumWindows(Some(enum_close_windows), ptr);
    }
    ctx.posted
}

fn command_line(binary: &OsStr, arguments: &[OsString]) -> io::Result<Vec<u16>> {
    const QUOTE: u16 = b'"' as u16;
    const BACKSLASH: u16 = b'\\' as u16;
    let mut line = Vec::new();
    for arg in std::iter::once(binary).chain(arguments.iter().map(OsString::as_os_str)) {
        if !line.is_empty() {
            line.push(b' ' as u16);
        }
        line.push(QUOTE);
        let mut backslashes = 0;
        for unit in arg.encode_wide() {
            match unit {
                0 => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "参数包含空字符。",
                    ))
                }
                BACKSLASH => backslashes += 1,
                _ => {
                    let escaped = if unit == QUOTE {
                        backslashes * 2 + 1
                    } else {
                        backslashes
                    };
                    line.extend(std::iter::repeat_n(BACKSLASH, escaped));
                    backslashes = 0;
                    line.push(unit);
                }
            }
        }
        line.extend(std::iter::repeat_n(BACKSLASH, backslashes * 2));
        line.push(QUOTE);
    }
    line.push(0);
    Ok(line)
}

unsafe extern "system" fn ignore_break(event: u32) -> i32 {
    i32::from(event == CTRL_BREAK_EVENT)
}

pub fn send_break(pid: u32) -> io::Result<()> {
    // This runs in the detached helper, which exits immediately after sending the signal.
    unsafe {
        win32(AttachConsole(pid))?;
        win32(SetConsoleCtrlHandler(Some(ignore_break), 1))?;
        win32(GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0))
    }
}

fn build_agent_environment<I>(vars: I, proxy_url: &str, no_proxy: &str) -> Vec<u16>
where
    I: IntoIterator<Item = (OsString, OsString)>,
{
    build_environment(
        vars,
        |name| {
            !matches!(
                name.to_ascii_uppercase().as_str(),
                "HTTP_PROXY" | "HTTPS_PROXY" | "ALL_PROXY" | "NO_PROXY"
            )
        },
        &[
            ("HTTP_PROXY", proxy_url),
            ("HTTPS_PROXY", proxy_url),
            ("NO_PROXY", no_proxy),
        ],
    )
}

fn build_environment<I, F>(vars: I, keep: F, overrides: &[(&str, &str)]) -> Vec<u16>
where
    I: IntoIterator<Item = (OsString, OsString)>,
    F: Fn(&str) -> bool,
{
    let mut entries: Vec<(OsString, OsString)> = vars
        .into_iter()
        .filter(|(name, _)| keep(&name.to_string_lossy()))
        .collect();
    for &(name, value) in overrides {
        entries.push((OsString::from(name), OsString::from(value)));
    }
    entries.sort_unstable_by_key(|(name, _)| name.to_string_lossy().to_ascii_uppercase());
    let mut environment = Vec::new();
    for (name, value) in entries {
        environment.extend(
            name.encode_wide()
                .chain([b'=' as u16])
                .chain(value.encode_wide())
                .chain([0]),
        );
    }
    if environment.is_empty() {
        environment.push(0);
    }
    environment.push(0);
    environment
}

#[cfg(test)]
mod tests {
    use super::build_agent_environment;
    use std::ffi::OsString;

    fn decode_block(block: &[u16]) -> Vec<String> {
        block
            .split(|&unit| unit == 0)
            .filter(|entry| !entry.is_empty())
            .map(String::from_utf16_lossy)
            .collect()
    }

    #[test]
    fn agent_environment_overrides_system_proxy_vars_and_clears_all_proxy() {
        let base = vec![
            (OsString::from("Path"), OsString::from(r"C:\Windows")),
            (
                OsString::from("http_proxy"),
                OsString::from("http://127.0.0.1:10808"),
            ),
            (
                OsString::from("HTTPS_PROXY"),
                OsString::from("http://127.0.0.1:10808"),
            ),
            (
                OsString::from("ALL_PROXY"),
                OsString::from("socks5://127.0.0.1:10808"),
            ),
            (OsString::from("no_proxy"), OsString::from("example.local")),
        ];
        let block =
            build_agent_environment(base, "http://127.0.0.1:10818", "localhost,127.0.0.1,::1");
        let entries = decode_block(&block);
        assert_eq!(
            entries,
            vec![
                "HTTPS_PROXY=http://127.0.0.1:10818",
                "HTTP_PROXY=http://127.0.0.1:10818",
                "NO_PROXY=localhost,127.0.0.1,::1",
                r"Path=C:\Windows",
            ]
        );
        assert!(block.ends_with(&[0, 0]));
    }
}
