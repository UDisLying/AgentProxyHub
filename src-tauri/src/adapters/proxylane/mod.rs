use super::windows::{
    processes::{
        find_root_candidate, find_running_by_identities, launch_native_browser, wait_for,
        AgentProcess, Conflict, LaunchInfo, NO_PROXY_LIST,
    },
    targets::{file_name, resolve_launch_target},
};
use crate::{adapters::windows::job::JobProcess, application::agents::AgentConfig};
use aph_rules::agents::launch::{plan_launch, LaunchMode, TargetFacts};
use std::{
    collections::HashSet,
    env,
    ffi::OsString,
    fs, io,
    os::windows::{
        io::{FromRawHandle, OwnedHandle},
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
use windows_sys::Win32::System::Threading::{CreateEventW, CREATE_NO_WINDOW};

const PROFILE: &str = "AgentProxyHub";
const RUNTIME_DIR: &str = "runtime";
const BROWSER_PROFILES_DIR: &str = "browser-profiles";
#[cfg(target_arch = "aarch64")]
const NATIVE_EXE: &str = "ProxyLaneARM64.exe";
#[cfg(not(target_arch = "aarch64"))]
const NATIVE_EXE: &str = "ProxyLane64.exe";

static LAUNCH_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub struct ProxyLaneHost {
    host: Option<JobProcess>,
    runtime_exe: Option<PathBuf>,
    active_port: Option<u16>,
}

impl ProxyLaneHost {
    pub(crate) fn running_port(&self) -> io::Result<Option<u16>> {
        match self.host.as_ref() {
            Some(host) if !host.wait(Duration::ZERO)? => Ok(self.active_port),
            _ => Ok(None),
        }
    }

    pub fn reconfigure_port(&mut self, data_dir: &Path, mixed_port: u16) -> io::Result<()> {
        let runtime_exe = stage_runtime(data_dir, mixed_port)?;
        if self.active_port.is_some_and(|old| old != mixed_port) {
            // ProxyLaneHost uses SILENT_BREAKAWAY_OK, so stopping ProxyLane64.exe does not kill user IDEs.
            self.stop()?;
        }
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
        let proxy_url = format!("http://127.0.0.1:{mixed_port}");
        let profile = data_dir.join(BROWSER_PROFILES_DIR).join(&agent.id);
        let plan = plan_launch(
            TargetFacts {
                file: file_name(&resolved.launch_path),
                identity: file_name(&resolved.primary_identity),
                packaged: resolved.packaged_aumid,
                isolated: agent.isolated_profile.unwrap_or(false),
            },
            &agent.args,
            &proxy_url,
            &profile.to_string_lossy(),
        );

        if plan.check_conflicts {
            let running_pids = find_running_by_identities(&identities)?;
            if !running_pids.is_empty() {
                let conflict = Conflict::capture(&identities, &HashSet::new())?;
                if !conflict.instances.is_empty() {
                    return Err(io::Error::new(io::ErrorKind::AlreadyExists, conflict));
                }
            }
        }

        let existing_pids: HashSet<u32> = find_running_by_identities(&identities)?
            .into_iter()
            .collect();

        let seq = LAUNCH_SEQ.fetch_add(1, Ordering::Relaxed);
        let launch = LaunchInfo {
            instance_id: seq,
            launch_port: mixed_port,
            mode: plan.mode,
            proxy_override: plan.proxy_override,
        };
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

        if plan.create_profile {
            fs::create_dir_all(&profile)?;
        }
        let target_args: Vec<OsString> = plan.args.into_iter().map(OsString::from).collect();
        if plan.mode == LaunchMode::Browser {
            return launch_native_browser(
                launch,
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
            self.stop()?;
        }

        let host_alive = self
            .host
            .as_ref()
            .is_some_and(|host| matches!(host.wait(Duration::ZERO), Ok(false)));

        if !host_alive {
            self.stop()?;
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
                        launch,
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
                launch,
                tracked: Mutex::new((pid, Arc::new(process))),
                identities,
                baseline_pids: existing_pids,
            })
        }
    }

    pub fn stop(&mut self) -> io::Result<()> {
        if let Some(host) = self.host.as_ref() {
            if !host.wait(Duration::ZERO)? {
                let result = host.terminate();
                if !host.wait(Duration::from_secs(2))? {
                    result?;
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "等待代理宿主退出超时。",
                    ));
                }
            }
        }
        self.host = None;
        Ok(())
    }
}

impl Drop for ProxyLaneHost {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn build_proxylane_cli_args(
    launch_spec: &OsString,
    packaged_aumid: bool,
    event_name: &str,
    target_args: &[OsString],
) -> Vec<OsString> {
    let mut args = vec![OsString::from("--auto"), "--profile".into(), PROFILE.into()];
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
    let storage = crate::adapters::storage::paths::runtime(data_dir).join("proxylane");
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
        if src_meta.len() == dst_meta.len() && src_meta.modified().ok() == dst_meta.modified().ok()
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
}
