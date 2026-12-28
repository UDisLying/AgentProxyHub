#![cfg_attr(windows, windows_subsystem = "windows")]

#[path = "../update_handoff.rs"]
mod update_handoff;

#[cfg(windows)]
mod win_impl {
    use super::update_handoff::{
        clear_pending_artifacts, install_log_path, now_unix_secs, sha256_file,
        write_install_result, HandoffMode, UpdateInstallResult, SINGLE_INSTANCE_MUTEX_NAME,
    };
    use std::{
        env,
        ffi::{OsStr, OsString},
        fs::{self, OpenOptions},
        io::{self, Write},
        mem::size_of,
        os::windows::{
            ffi::OsStrExt,
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
            process::CommandExt,
        },
        path::{Path, PathBuf},
        process::Command,
        thread,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::{
            CloseHandle, GetLastError, ERROR_ELEVATION_REQUIRED, WAIT_OBJECT_0, WAIT_TIMEOUT,
        },
        Storage::FileSystem::SYNCHRONIZE,
        System::Threading::{
            GetExitCodeProcess, OpenMutexW, OpenProcess, WaitForSingleObject,
            CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW,
            DETACHED_PROCESS, INFINITE, PROCESS_SYNCHRONIZE,
        },
        UI::{
            Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    };

    const WAIT_PARENT_TIMEOUT: Duration = Duration::from_secs(15);
    const WAIT_UNLOCK_TIMEOUT: Duration = Duration::from_secs(6);
    const WAIT_RELAUNCH_CHECK: Duration = Duration::from_millis(2500);
    const RESUME_MARKER_FILE: &str = "update-resume.json";

    #[derive(Debug)]
    struct HelperArgs {
        wait_pid: u32,
        installer: PathBuf,
        sha256: String,
        app_exe: PathBuf,
        data_dir: PathBuf,
        version: String,
        mode: HandoffMode,
    }

    struct Logger {
        path: PathBuf,
    }

    impl Logger {
        fn new(data_dir: &Path) -> Self {
            let path = install_log_path(data_dir);
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            Self { path }
        }

        fn log(&self, message: &str) {
            let ts = now_unix_secs();
            if let Ok(mut file) = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)
            {
                let _ = writeln!(file, "[{ts}] {message}");
            }
        }
    }

    pub fn main() {
        let args = match parse_args(env::args_os().skip(1)) {
            Ok(args) => args,
            Err(_) => std::process::exit(2),
        };
        let logger = Logger::new(&args.data_dir);
        logger.log(&format!(
            "=== aph-updater started: version={}, mode={:?}, wait_pid={}, installer={} ===",
            args.version,
            args.mode,
            args.wait_pid,
            args.installer.display()
        ));

        match run_handoff(&args, &logger) {
            Ok(()) => {
                logger.log("handoff completed successfully");
                std::process::exit(0);
            }
            Err((exit_code, reason)) => {
                logger.log(&format!(
                    "handoff failed (exit_code={exit_code:?}): {reason}"
                ));
                let _ = fs::remove_file(args.data_dir.join(RESUME_MARKER_FILE));
                let result = UpdateInstallResult {
                    version: args.version.clone(),
                    exit_code,
                    message: reason,
                    log_path: logger.path.to_string_lossy().into_owned(),
                    created_at: now_unix_secs(),
                };
                let _ = write_install_result(&args.data_dir, &result);
                if args.mode == HandoffMode::ImmediateRestart {
                    logger.log("relaunching previous version after install failure");
                    let _ = spawn_detached(&args.app_exe, &[]);
                }
                std::process::exit(1);
            }
        }
    }

    fn run_handoff(args: &HelperArgs, logger: &Logger) -> Result<(), (Option<i32>, String)> {
        if !super::update_handoff::strictly_newer(env!("CARGO_PKG_VERSION"), &args.version) {
            return Err((None, "目标必须为更高版本的正式安装包。".to_owned()));
        }
        if !args.installer.is_file() {
            return Err((
                None,
                format!("找不到已下载的安装包：{}", args.installer.display()),
            ));
        }

        let actual_hash = sha256_file(&args.installer)
            .map_err(|err| (None, format!("读取安装包校验和失败：{err}")))?;
        if !actual_hash.eq_ignore_ascii_case(&args.sha256) {
            return Err((
                None,
                "安装包完整性校验（SHA-256）未通过，已中止安装。请重新下载更新。".to_owned(),
            ));
        }
        logger.log("installer SHA-256 verified");

        wait_for_pid_exit(args.wait_pid, WAIT_PARENT_TIMEOUT, logger)?;
        wait_for_file_unlocked(&args.app_exe, WAIT_UNLOCK_TIMEOUT, logger);

        let nsis_args: Vec<&str> = match args.mode {
            HandoffMode::ImmediateRestart => vec!["/P", "/UPDATE", "/R"],
            HandoffMode::SilentOnExit => vec!["/S", "/UPDATE"],
        };
        logger.log(&format!(
            "running installer: {} {}",
            args.installer.display(),
            nsis_args.join(" ")
        ));

        let exit_code = run_installer_and_wait(&args.installer, &nsis_args, logger)?;
        logger.log(&format!("installer exited with code {exit_code}"));

        if exit_code != 0 {
            let reason = match exit_code {
                1 => "更新安装已被取消。".to_owned(),
                2 => "安装程序被中止，可能存在权限不足或文件仍被占用，请查看安装日志。".to_owned(),
                other => format!("更新安装程序异常退出（退出码 {other}）。"),
            };
            return Err((Some(exit_code), reason));
        }

        clear_pending_artifacts(&args.data_dir);
        logger.log("cleared pending update artifacts");

        if args.mode == HandoffMode::ImmediateRestart {
            ensure_app_relaunched(&args.app_exe, logger);
        }
        Ok(())
    }

    fn wait_for_pid_exit(
        pid: u32,
        timeout: Duration,
        logger: &Logger,
    ) -> Result<(), (Option<i32>, String)> {
        if pid == 0 {
            return Ok(());
        }
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        if handle.is_null() {
            logger.log(&format!("parent pid {pid} already exited"));
            return Ok(());
        }
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        let wait =
            unsafe { WaitForSingleObject(handle.as_raw_handle(), timeout.as_millis() as u32) };
        match wait {
            WAIT_OBJECT_0 => {
                logger.log(&format!("parent pid {pid} exited cleanly"));
                Ok(())
            }
            WAIT_TIMEOUT => Err((
                None,
                format!("等待旧版 AgentProxyHub（PID {pid}）退出超时，已中止更新。"),
            )),
            _ => {
                let err = io::Error::last_os_error();
                Err((None, format!("等待旧版进程退出失败：{err}")))
            }
        }
    }

    fn wait_for_file_unlocked(path: &Path, timeout: Duration, logger: &Logger) {
        if !path.exists() {
            return;
        }
        let deadline = Instant::now() + timeout;
        loop {
            match OpenOptions::new().read(true).write(true).open(path) {
                Ok(_) => {
                    logger.log(&format!("target executable unlocked: {}", path.display()));
                    return;
                }
                Err(err) => {
                    if Instant::now() >= deadline {
                        logger.log(&format!(
                            "warning: target executable still locked after {:?} ({err}), continuing to installer",
                            timeout
                        ));
                        return;
                    }
                    thread::sleep(Duration::from_millis(200));
                }
            }
        }
    }

    fn run_installer_and_wait(
        installer: &Path,
        args: &[&str],
        logger: &Logger,
    ) -> Result<i32, (Option<i32>, String)> {
        match Command::new(installer).args(args).status() {
            Ok(status) => Ok(status.code().unwrap_or(-1)),
            Err(err) if err.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED as i32) => {
                logger.log("installer requires UAC elevation, retrying via ShellExecuteExW(runas)");
                run_elevated_and_wait(installer, args)
            }
            Err(err) => Err((None, format!("无法启动更新安装程序：{err}"))),
        }
    }

    fn run_elevated_and_wait(
        installer: &Path,
        args: &[&str],
    ) -> Result<i32, (Option<i32>, String)> {
        let verb = encode_wide(OsStr::new("runas"));
        let file = encode_wide(installer.as_os_str());
        let params_joined = args.join(" ");
        let params = encode_wide(OsStr::new(&params_joined));

        let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = SW_SHOWNORMAL;

        let ok = unsafe { ShellExecuteExW(&mut info) };
        if ok == 0 {
            let code = unsafe { GetLastError() };
            return Err((
                None,
                if code == 1223 {
                    "管理员权限确认（UAC）已被取消，更新未执行。".to_owned()
                } else {
                    format!("请求管理员权限运行安装程序失败（错误码 {code}）。")
                },
            ));
        }

        if info.hProcess.is_null() {
            return Ok(0);
        }
        unsafe {
            WaitForSingleObject(info.hProcess, INFINITE);
            let mut exit_code: u32 = 0;
            let got = GetExitCodeProcess(info.hProcess, &mut exit_code);
            CloseHandle(info.hProcess);
            if got == 0 {
                return Err((None, "无法获取提权安装程序的退出码。".to_owned()));
            }
            Ok(exit_code as i32)
        }
    }

    fn ensure_app_relaunched(app_exe: &Path, logger: &Logger) {
        let deadline = Instant::now() + WAIT_RELAUNCH_CHECK;
        while Instant::now() < deadline {
            if is_single_instance_mutex_present() {
                logger.log("detected relaunched AgentProxyHub instance");
                return;
            }
            thread::sleep(Duration::from_millis(250));
        }
        logger.log("NSIS did not relaunch app within timeout, launching fallback");
        if let Err(err) = spawn_detached(app_exe, &[]) {
            logger.log(&format!("fallback relaunch failed: {err}"));
        }
    }

    fn is_single_instance_mutex_present() -> bool {
        let wide = encode_wide(OsStr::new(SINGLE_INSTANCE_MUTEX_NAME));
        let handle = unsafe { OpenMutexW(SYNCHRONIZE, 0, wide.as_ptr()) };
        if handle.is_null() {
            false
        } else {
            unsafe { CloseHandle(handle) };
            true
        }
    }

    fn spawn_detached(exe: &Path, args: &[&str]) -> io::Result<()> {
        if !exe.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("executable not found: {}", exe.display()),
            ));
        }
        let flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW;
        let with_breakaway = Command::new(exe)
            .args(args)
            .creation_flags(flags | CREATE_BREAKAWAY_FROM_JOB)
            .spawn();
        match with_breakaway {
            Ok(_) => Ok(()),
            Err(_) => {
                Command::new(exe).args(args).creation_flags(flags).spawn()?;
                Ok(())
            }
        }
    }

    fn encode_wide(value: &OsStr) -> Vec<u16> {
        value.encode_wide().chain([0]).collect()
    }

    fn parse_args<I>(iter: I) -> Result<HelperArgs, String>
    where
        I: IntoIterator<Item = OsString>,
    {
        let mut iter = iter.into_iter();
        let mut wait_pid: Option<u32> = None;
        let mut installer: Option<PathBuf> = None;
        let mut sha256: Option<String> = None;
        let mut app_exe: Option<PathBuf> = None;
        let mut data_dir: Option<PathBuf> = None;
        let mut version: Option<String> = None;
        let mut mode = HandoffMode::ImmediateRestart;

        while let Some(flag) = iter.next() {
            let key = flag.to_string_lossy();
            let mut next_val = || {
                iter.next()
                    .ok_or_else(|| format!("missing value for argument {key}"))
            };
            match key.as_ref() {
                "--wait-pid" => {
                    let raw = next_val()?;
                    let parsed = raw
                        .to_string_lossy()
                        .parse::<u32>()
                        .map_err(|_| "invalid --wait-pid".to_owned())?;
                    wait_pid = Some(parsed);
                }
                "--installer" => installer = Some(PathBuf::from(next_val()?)),
                "--sha256" => sha256 = Some(next_val()?.to_string_lossy().into_owned()),
                "--app-exe" => app_exe = Some(PathBuf::from(next_val()?)),
                "--data-dir" => data_dir = Some(PathBuf::from(next_val()?)),
                "--version" => version = Some(next_val()?.to_string_lossy().into_owned()),
                "--mode" => {
                    let raw = next_val()?.to_string_lossy().into_owned();
                    mode = HandoffMode::from_arg(&raw)
                        .ok_or_else(|| format!("invalid --mode: {raw}"))?;
                }
                other => return Err(format!("unknown argument: {other}")),
            }
        }

        Ok(HelperArgs {
            wait_pid: wait_pid.ok_or("missing --wait-pid")?,
            installer: installer.ok_or("missing --installer")?,
            sha256: sha256.ok_or("missing --sha256")?,
            app_exe: app_exe.ok_or("missing --app-exe")?,
            data_dir: data_dir.ok_or("missing --data-dir")?,
            version: version.ok_or("missing --version")?,
            mode,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn parses_valid_handoff_arguments() {
            let args = parse_args([
                OsString::from("--wait-pid"),
                OsString::from("4242"),
                OsString::from("--installer"),
                OsString::from(r"C:\Temp\setup.exe"),
                OsString::from("--sha256"),
                OsString::from("abcdef"),
                OsString::from("--app-exe"),
                OsString::from(r"C:\App\agent-proxy-hub.exe"),
                OsString::from("--data-dir"),
                OsString::from(r"C:\Data"),
                OsString::from("--version"),
                OsString::from("2.3.0"),
                OsString::from("--mode"),
                OsString::from("silent-on-exit"),
            ])
            .unwrap();
            assert_eq!(args.wait_pid, 4242);
            assert_eq!(args.version, "2.3.0");
            assert_eq!(args.mode, HandoffMode::SilentOnExit);
        }

        #[test]
        fn waits_for_real_child_process_to_exit() {
            let dir = tempfile::tempdir().unwrap();
            let logger = Logger::new(dir.path());
            let mut child = Command::new("cmd.exe")
                .args(["/C", "ping -n 1 127.0.0.1 >nul"])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .unwrap();
            let pid = child.id();
            let res = wait_for_pid_exit(pid, Duration::from_secs(5), &logger);
            let _ = child.wait();
            assert!(res.is_ok());
        }
    }
}

#[cfg(windows)]
fn main() {
    win_impl::main();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("aph-updater requires Windows.");
    std::process::exit(1);
}
