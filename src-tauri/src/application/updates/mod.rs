use crate::{
    adapters::storage::settings,
    adapters::updates::{network::*, staging::*},
    adapters::windows::single_instance::SingleInstanceHolder,
    application::core::CoreManager,
    application::lifecycle::{self, ShutdownMode},
    desktop::events,
    update_handoff::{
        clear_pending_artifacts, consume_install_result, now_unix_secs, read_pending_record,
        strictly_newer, write_pending_record, HandoffMode,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::{ipc::Channel, AppHandle, Manager};
use tauri_plugin_updater::Update;
use tempfile::NamedTempFile;
pub const RELEASES_URL: &str = "https://github.com/UDisLying/AgentProxyHub/releases";
pub(crate) const RELEASE_TAG_URL_PREFIX: &str =
    "https://github.com/UDisLying/AgentProxyHub/releases/tag/v";
const RESUME_MARKER_FILE: &str = "update-resume.json";
const AUTO_CHECK_STARTUP_DELAY_SECS: u64 = 15;
const AUTO_CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;
const RESUME_MARKER_TTL_SECS: u64 = 5 * 60;
const DOWNLOAD_TIMEOUT_SECS: u64 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateNetworkRoute {
    LocalProxy,
    Direct,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdatePhase {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    ReadyToInstall,
    Installing,
    Error,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateMetadata {
    pub version: String,
    pub current_version: String,
    pub pub_date: Option<String>,
    pub notes: String,
    pub network_route: UpdateNetworkRoute,
    pub release_url: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    pub phase: UpdatePhase,
    pub current_version: String,
    pub updater_supported: bool,
    pub pubkey_configured: bool,
    pub last_checked_at: Option<u64>,
    pub update: Option<UpdateMetadata>,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub install_on_exit: bool,
    pub error: Option<String>,
    pub skipped_version: Option<String>,
    pub releases_url: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgressEvent {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub finished: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateResumeMarker {
    pub resume_core: bool,
    pub show_window: bool,
    pub from_version: String,
    pub to_version: String,
    pub created_at: u64,
}

struct PendingUpdate {
    update: Option<Update>,
    metadata: UpdateMetadata,
    staged: Option<StagedInstaller>,
    install_on_exit: bool,
}

struct InnerState {
    phase: UpdatePhase,
    last_checked_at: Option<u64>,
    pending: Option<PendingUpdate>,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
    error: Option<String>,
    skipped_version: Option<String>,
}

impl Default for InnerState {
    fn default() -> Self {
        Self {
            phase: UpdatePhase::Idle,
            last_checked_at: None,
            pending: None,
            downloaded_bytes: 0,
            total_bytes: None,
            error: None,
            skipped_version: None,
        }
    }
}

#[derive(Clone, Default)]
pub struct UpdateManager {
    inner: Arc<Mutex<InnerState>>,
}

impl UpdateManager {
    /// Restores any previously downloaded & verified installer from disk and consumes
    /// a failure result written by `aph-updater` if the last install attempt failed.
    pub fn restore_from_disk(&self, app: &AppHandle) {
        let Ok(dir) = crate::data_dir(app) else {
            return;
        };
        let current_version = app.package_info().version.to_string();
        let last_result = consume_install_result(&dir);

        let restored_record = restore_staged(&dir, &current_version);

        let mut changed = false;
        if let Ok(mut guard) = self.inner.lock() {
            if let Some((record, path)) = restored_record {
                let size_bytes = record.size_bytes;
                guard.pending = Some(PendingUpdate {
                    update: None,
                    metadata: UpdateMetadata {
                        version: record.version,
                        current_version: current_version.clone(),
                        pub_date: record.pub_date,
                        notes: record.notes,
                        network_route: UpdateNetworkRoute::Direct,
                        release_url: record.release_url,
                    },
                    staged: Some(StagedInstaller {
                        path,
                        sha256: record.sha256,
                        size_bytes,
                    }),
                    install_on_exit: record.install_on_exit,
                });
                guard.downloaded_bytes = size_bytes;
                guard.total_bytes = Some(size_bytes);
                guard.phase = UpdatePhase::ReadyToInstall;
                changed = true;
            }

            if let Some(res) = last_result {
                if strictly_newer(&current_version, &res.version) {
                    guard.error = Some(format!(
                        "上次安装 v{} 未完成：{}（安装日志：{}）",
                        res.version, res.message, res.log_path
                    ));
                    if guard.pending.is_none() {
                        guard.phase = UpdatePhase::Error;
                    }
                    changed = true;
                }
            }
        }

        if changed {
            self.emit_state(app);
            events::refresh_tray(app);
        }
    }

    pub fn snapshot(&self, app: &AppHandle) -> UpdateState {
        let current_version = app.package_info().version.to_string();
        let pubkey_configured = is_pubkey_configured(app);
        let updater_supported = is_install_supported(pubkey_configured);
        let persisted = crate::data_dir(app)
            .ok()
            .and_then(|dir| settings::load(&dir).ok());

        let guard = self.inner.lock().ok();
        match guard {
            Some(state) => UpdateState {
                phase: state.phase,
                current_version,
                updater_supported,
                pubkey_configured,
                last_checked_at: state
                    .last_checked_at
                    .or_else(|| persisted.as_ref().and_then(|s| s.last_update_check_at)),
                update: state.pending.as_ref().map(|p| p.metadata.clone()),
                downloaded_bytes: state.downloaded_bytes,
                total_bytes: state.total_bytes,
                install_on_exit: state
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.staged.is_some() && p.install_on_exit),
                error: state.error.clone(),
                skipped_version: state
                    .skipped_version
                    .clone()
                    .or_else(|| persisted.and_then(|s| s.skipped_update_version)),
                releases_url: RELEASES_URL.to_owned(),
            },
            None => UpdateState {
                phase: UpdatePhase::Error,
                current_version,
                updater_supported,
                pubkey_configured,
                last_checked_at: persisted.as_ref().and_then(|s| s.last_update_check_at),
                update: None,
                downloaded_bytes: 0,
                total_bytes: None,
                install_on_exit: false,
                error: Some("更新器状态锁异常。".to_owned()),
                skipped_version: persisted.and_then(|s| s.skipped_update_version),
                releases_url: RELEASES_URL.to_owned(),
            },
        }
    }

    pub fn available_version_for_tray(&self) -> Option<String> {
        let guard = self.inner.lock().ok()?;
        let pending = guard.pending.as_ref()?;
        if !matches!(
            guard.phase,
            UpdatePhase::Available | UpdatePhase::Downloading | UpdatePhase::ReadyToInstall
        ) {
            return None;
        }
        if guard
            .skipped_version
            .as_deref()
            .is_some_and(|skipped| skipped == pending.metadata.version)
        {
            return None;
        }
        Some(pending.metadata.version.clone())
    }

    pub fn install_on_exit_version_for_tray(&self) -> Option<String> {
        let guard = self.inner.lock().ok()?;
        let pending = guard.pending.as_ref()?;
        if pending.staged.is_some() && pending.install_on_exit {
            Some(pending.metadata.version.clone())
        } else {
            None
        }
    }

    pub async fn check(&self, app: &AppHandle, manual: bool) -> Result<UpdateState, String> {
        if app.state::<lifecycle::Shutdown>().started() {
            return Err("AgentProxyHub 正在退出。".to_owned());
        }

        let dir = crate::data_dir(app)?;
        let saved_settings = settings::load(&dir).ok();
        let now = now_unix_secs();

        if !manual {
            if let Some(cfg) = &saved_settings {
                if !cfg.auto_check_updates || !should_auto_check(cfg.last_update_check_at, now) {
                    return Ok(self.snapshot(app));
                }
            }
        }

        {
            let mut guard = self.inner.lock().map_err(|err| err.to_string())?;
            if matches!(
                guard.phase,
                UpdatePhase::Checking | UpdatePhase::Downloading | UpdatePhase::Installing
            ) {
                drop(guard);
                return Ok(self.snapshot(app));
            }
            guard.phase = UpdatePhase::Checking;
            guard.error = None;
            if let Some(cfg) = &saved_settings {
                guard.skipped_version = cfg.skipped_update_version.clone();
                guard.last_checked_at = cfg.last_update_check_at;
            }
        }
        self.emit_state(app);

        let local_proxy_port = resolve_local_proxy_port(app);
        let check_result = run_dual_path_check(app, local_proxy_port)
            .await
            .and_then(|found| {
                if found
                    .as_ref()
                    .is_some_and(|(update, _)| !valid_target(app, &update.version))
                {
                    return Err("更新清单中的目标版本无效或不高于当前版本。".to_owned());
                }
                Ok(found)
            });

        let checked_at = now_unix_secs();
        match check_result {
            Ok(Some((update, route))) => {
                let version = update.version.clone();
                let metadata = UpdateMetadata {
                    version: version.clone(),
                    current_version: update.current_version.clone(),
                    pub_date: update.date.map(|d| d.to_string()),
                    notes: update.body.clone().unwrap_or_default(),
                    network_route: route,
                    release_url: format!("{RELEASE_TAG_URL_PREFIX}{version}"),
                };

                let mut next_skipped = saved_settings
                    .as_ref()
                    .and_then(|s| s.skipped_update_version.clone());
                if manual && next_skipped.as_deref() == Some(version.as_str()) {
                    next_skipped = None;
                }
                let _ = persist_check_metadata(
                    &dir,
                    checked_at,
                    manual.then_some(next_skipped.clone()),
                );

                {
                    let mut guard = self.inner.lock().map_err(|err| err.to_string())?;
                    let keep_staged = guard.pending.as_ref().is_some_and(|prev| {
                        prev.metadata.version == metadata.version
                            && prev
                                .staged
                                .as_ref()
                                .is_some_and(|staged| staged.path.is_file())
                    });
                    if keep_staged {
                        let staged_size = if let Some(prev) = guard.pending.as_mut() {
                            prev.metadata = metadata;
                            prev.update = Some(update);
                            prev.staged.as_ref().map(|s| s.size_bytes)
                        } else {
                            None
                        };
                        if let Some(size) = staged_size {
                            guard.downloaded_bytes = size;
                            guard.total_bytes = Some(size);
                        }
                        guard.phase = UpdatePhase::ReadyToInstall;
                    } else {
                        clear_pending_artifacts(&dir);
                        guard.pending = Some(PendingUpdate {
                            update: Some(update),
                            metadata,
                            staged: None,
                            install_on_exit: false,
                        });
                        guard.downloaded_bytes = 0;
                        guard.total_bytes = None;
                        guard.phase = UpdatePhase::Available;
                    }
                    guard.last_checked_at = Some(checked_at);
                    guard.skipped_version = next_skipped;
                    guard.error = None;
                }
                let snapshot = self.snapshot(app);
                self.emit_state(app);
                events::refresh_tray(app);
                Ok(snapshot)
            }
            Ok(None) => {
                let _ = persist_check_metadata(&dir, checked_at, None);
                clear_pending_artifacts(&dir);
                {
                    let mut guard = self.inner.lock().map_err(|err| err.to_string())?;
                    guard.phase = UpdatePhase::UpToDate;
                    guard.pending = None;
                    guard.downloaded_bytes = 0;
                    guard.total_bytes = None;
                    guard.last_checked_at = Some(checked_at);
                    guard.error = None;
                }
                let snapshot = self.snapshot(app);
                self.emit_state(app);
                events::refresh_tray(app);
                Ok(snapshot)
            }
            Err(message) => {
                {
                    let mut guard = self.inner.lock().map_err(|err| err.to_string())?;
                    let has_staged = guard
                        .pending
                        .as_ref()
                        .is_some_and(|p| p.staged.as_ref().is_some_and(|s| s.path.is_file()));
                    guard.phase = if has_staged {
                        UpdatePhase::ReadyToInstall
                    } else if manual {
                        UpdatePhase::Error
                    } else {
                        UpdatePhase::Idle
                    };
                    guard.error = if manual { Some(message.clone()) } else { None };
                }
                let snapshot = self.snapshot(app);
                self.emit_state(app);
                if manual {
                    Err(message)
                } else {
                    Ok(snapshot)
                }
            }
        }
    }

    pub async fn download(
        &self,
        app: &AppHandle,
        on_progress: Channel<UpdateProgressEvent>,
    ) -> Result<UpdateState, String> {
        if app.state::<lifecycle::Shutdown>().started() {
            return Err("AgentProxyHub 正在退出。".to_owned());
        }
        let pubkey_configured = is_pubkey_configured(app);
        if !pubkey_configured {
            return Err(
                "当前构建尚未配置更新验签公钥（plugins.updater.pubkey），无法执行应用内下载验签。"
                    .to_owned(),
            );
        }

        let (mut target_update, metadata_snapshot) = {
            let mut guard = self.inner.lock().map_err(|err| err.to_string())?;
            if guard.phase == UpdatePhase::Downloading {
                return Err("正在下载更新，请稍候。".to_owned());
            }
            if guard.phase == UpdatePhase::Installing {
                return Err("正在安装更新，请勿重复操作。".to_owned());
            }
            let (already_staged_len, cloned_update, metadata) = {
                let Some(pending) = guard.pending.as_ref() else {
                    return Err("当前没有可下载的更新，请先检查更新。".to_owned());
                };
                let staged_len = pending
                    .staged
                    .as_ref()
                    .filter(|s| s.path.is_file())
                    .map(|s| s.size_bytes);
                (staged_len, pending.update.clone(), pending.metadata.clone())
            };
            if let Some(total) = already_staged_len {
                guard.phase = UpdatePhase::ReadyToInstall;
                let _ = on_progress.send(UpdateProgressEvent {
                    downloaded_bytes: total,
                    total_bytes: Some(total),
                    finished: true,
                });
                drop(guard);
                return Ok(self.snapshot(app));
            }
            let Some(update) = cloned_update else {
                return Err("更新元数据已失效，请重新点击检查更新。".to_owned());
            };
            guard.phase = UpdatePhase::Downloading;
            guard.downloaded_bytes = 0;
            guard.total_bytes = None;
            guard.error = None;
            (update, metadata)
        };
        self.emit_state(app);

        target_update.timeout = Some(Duration::from_secs(DOWNLOAD_TIMEOUT_SECS));
        let local_proxy_port = resolve_local_proxy_port(app);

        let download_result = run_dual_path_download(
            target_update.clone(),
            local_proxy_port,
            &|downloaded_bytes, total_bytes| {
                if let Ok(mut guard) = self.inner.lock() {
                    guard.downloaded_bytes = downloaded_bytes;
                    guard.total_bytes = total_bytes;
                }
                let _ = on_progress.send(UpdateProgressEvent {
                    downloaded_bytes,
                    total_bytes,
                    finished: false,
                });
            },
        )
        .await;

        let (bytes, route) = match download_result {
            Ok(result) => result,
            Err(message) => {
                if let Ok(mut guard) = self.inner.lock() {
                    guard.phase = UpdatePhase::Error;
                    guard.error = Some(message.clone());
                }
                self.emit_state(app);
                return Err(message);
            }
        };

        // Verify cryptographic Minisign signature immediately after download, before staging on disk.
        if let Err(err) = target_update.verify(&bytes) {
            let message = format_updater_error(&err, None);
            if let Ok(mut guard) = self.inner.lock() {
                guard.phase = UpdatePhase::Error;
                guard.error = Some(message.clone());
            }
            self.emit_state(app);
            return Err(message);
        }

        let dir = crate::data_dir(app)?;
        let staged = match stage_verified_installer(&dir, &metadata_snapshot, &bytes) {
            Ok(staged) => staged,
            Err(err) => {
                let message = format!("保存已验签更新包到本地缓存失败：{err}");
                if let Ok(mut guard) = self.inner.lock() {
                    guard.phase = UpdatePhase::Error;
                    guard.error = Some(message.clone());
                }
                self.emit_state(app);
                return Err(message);
            }
        };

        let total = staged.size_bytes;
        {
            let mut guard = self.inner.lock().map_err(|err| err.to_string())?;
            if let Some(pending) = guard.pending.as_mut() {
                pending.staged = Some(staged);
                pending.metadata.network_route = route;
                pending.install_on_exit = false;
            }
            guard.downloaded_bytes = total;
            guard.total_bytes = Some(total);
            guard.phase = UpdatePhase::ReadyToInstall;
            guard.error = None;
        }
        let _ = on_progress.send(UpdateProgressEvent {
            downloaded_bytes: total,
            total_bytes: Some(total),
            finished: true,
        });
        let snapshot = self.snapshot(app);
        self.emit_state(app);
        events::refresh_tray(app);
        Ok(snapshot)
    }

    pub fn set_install_on_exit(
        &self,
        app: &AppHandle,
        enabled: bool,
    ) -> Result<UpdateState, String> {
        let dir = crate::data_dir(app)?;
        {
            let mut guard = self.inner.lock().map_err(|err| err.to_string())?;
            let Some(pending) = guard.pending.as_mut() else {
                return Err("当前没有已下载就绪的更新包。".to_owned());
            };
            if pending.staged.is_none() {
                return Err("更新包尚未下载完成，请先下载更新。".to_owned());
            }
            if enabled && !valid_target(app, &pending.metadata.version) {
                return Err("只能预约安装更高版本。".to_owned());
            }
            let mut record = read_pending_record(&dir).ok_or("找不到已下载的更新记录。")?;
            if record.version != pending.metadata.version
                || !pending.staged.as_ref().is_some_and(|item| {
                    item.sha256.eq_ignore_ascii_case(&record.sha256)
                        && item.path == PathBuf::from(&record.installer_path)
                })
            {
                return Err("已下载的更新记录发生变化，请重新检查。".to_owned());
            }
            record.install_on_exit = enabled;
            write_pending_record(&dir, &record).map_err(|e| e.to_string())?;
            pending.install_on_exit = enabled;
        }

        let snapshot = self.snapshot(app);
        self.emit_state(app);
        events::refresh_tray(app);
        Ok(snapshot)
    }

    pub async fn install(&self, app: &AppHandle, mode: ShutdownMode) -> Result<(), String> {
        let pubkey_configured = is_pubkey_configured(app);
        if !is_install_supported(pubkey_configured) {
            return Err(
                "开发调试态或未配置验签公钥的构建不支持原地覆盖安装，请使用正式安装包版本。"
                    .to_owned(),
            );
        }

        let dir = crate::data_dir(app)?;
        let current_exe =
            env::current_exe().map_err(|err| format!("无法获取当前程序路径：{err}"))?;
        let (staged, target_version) = {
            let mut guard = self.inner.lock().map_err(|err| err.to_string())?;
            if guard.phase != UpdatePhase::ReadyToInstall {
                return Err("请等待更新包就绪后再安装。".to_owned());
            }
            let (staged, version) = {
                let Some(pending) = guard.pending.as_ref() else {
                    return Err("未找到已下载的更新包，请重新检查并下载。".to_owned());
                };
                let Some(staged) = pending.staged.clone() else {
                    return Err("更新包尚未下载完成，请先下载更新。".to_owned());
                };
                if !still_pending(
                    &dir,
                    &app.package_info().version.to_string(),
                    &pending.metadata.version,
                    &staged,
                    HandoffMode::ImmediateRestart,
                ) {
                    return Err("安装目标版本已失效，请重新检查更新。".into());
                }
                (staged, pending.metadata.version.clone())
            };
            guard.phase = UpdatePhase::Installing;
            guard.error = None;
            (staged, version)
        };
        self.emit_state(app);

        // Step 1: Verify staged installer integrity & helper availability BEFORE disrupting proxy.
        let verify_res = verify_staged_and_prepare_helper(&staged, &current_exe);
        let temp_helper_path = match verify_res {
            Ok(path) => path,
            Err(message) => {
                if let Ok(mut guard) = self.inner.lock() {
                    guard.phase = if staged.path.is_file() {
                        UpdatePhase::ReadyToInstall
                    } else {
                        UpdatePhase::Error
                    };
                    guard.error = Some(message.clone());
                }
                self.emit_state(app);
                return Err(message);
            }
        };

        // Step 2: Persist one-shot post-update restore marker if core is running.
        let core_was_running = app
            .state::<CoreManager>()
            .status()
            .map(|s| s.running)
            .unwrap_or(false);
        let marker = UpdateResumeMarker {
            resume_core: core_was_running,
            show_window: true,
            from_version: app.package_info().version.to_string(),
            to_version: target_version.clone(),
            created_at: now_unix_secs(),
        };
        if let Err(err) = write_resume_marker(&dir, &marker) {
            if let Ok(mut guard) = self.inner.lock() {
                guard.phase = UpdatePhase::ReadyToInstall;
            }
            self.emit_state(app);
            return Err(format!("无法保存升级恢复标记：{err}"));
        }

        // Step 3: Stop sidecars, spawn the waiting helper while still holding the mutex,
        // and exit cleanly so aph-updater waits for this PID to vanish before invoking NSIS.
        let app_for_install = app.clone();
        let dir_for_handoff = dir.clone();
        let install_res = tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
            if let Err(err) = lifecycle::shutdown_for_update(&app_for_install, mode) {
                remove_resume_marker(&dir_for_handoff);
                return Err(format!("安装前停止服务失败：{err}"));
            }

            if let Err(err) = spawn_detached_helper(
                &temp_helper_path,
                std::process::id(),
                &staged,
                &current_exe,
                &dir_for_handoff,
                &target_version,
                HandoffMode::ImmediateRestart,
            ) {
                lifecycle::restore_running_after_update_failure(&app_for_install);
                remove_resume_marker(&dir_for_handoff);
                return Err(format!("启动独立更新交接器失败：{err}"));
            }

            app_for_install.state::<lifecycle::Shutdown>().complete();
            app_for_install.state::<SingleInstanceHolder>().release();
            // Trigger clean app exit and ensure process terminates promptly so the helper
            // sees this PID disappear and launches NSIS with zero file locks.
            app_for_install.exit(0);
            std::thread::sleep(Duration::from_millis(150));
            std::process::exit(0);
        })
        .await
        .map_err(|err| err.to_string())?;

        if let Err(message) = install_res {
            if let Ok(mut guard) = self.inner.lock() {
                guard.phase = UpdatePhase::ReadyToInstall;
                guard.error = Some(message.clone());
            }
            self.emit_state(app);
            return Err(message);
        }
        Ok(())
    }

    /// Called by `lifecycle::execute_shutdown` right before `app.exit(0)` when the user quits normally.
    /// If "install on exit" was scheduled with a valid staged installer, hands off to `aph-updater`
    /// in silent mode so the update installs cleanly after the process exits.
    pub fn launch_install_on_exit_if_scheduled(&self, app: &AppHandle) {
        let Some((staged, version)) = (|| {
            let guard = self.inner.lock().ok()?;
            let pending = guard.pending.as_ref()?;
            if !pending.install_on_exit
                || !valid_target(app, &pending.metadata.version)
                || !is_install_supported(is_pubkey_configured(app))
            {
                return None;
            }
            let staged = pending.staged.clone()?;
            Some((staged, pending.metadata.version.clone()))
        })() else {
            return;
        };

        let Ok(dir) = crate::data_dir(app) else {
            return;
        };
        let Ok(current_exe) = env::current_exe() else {
            return;
        };
        let Ok(temp_helper) = verify_staged_and_prepare_helper(&staged, &current_exe) else {
            return;
        };

        if spawn_detached_helper(
            &temp_helper,
            std::process::id(),
            &staged,
            &current_exe,
            &dir,
            &version,
            HandoffMode::SilentOnExit,
        )
        .is_ok()
        {
            app.state::<SingleInstanceHolder>().release();
        }
    }

    pub fn skip_version(&self, app: &AppHandle, version: String) -> Result<UpdateState, String> {
        let trimmed = version.trim().to_owned();
        if trimmed.is_empty() {
            return Err("版本号不能为空。".to_owned());
        }
        let dir = crate::data_dir(app)?;
        crate::application::config::update(&dir, |cfg| {
            cfg.skipped_update_version = Some(trimmed.clone())
        })
        .map_err(|e| e.to_string())?;

        if let Ok(mut guard) = self.inner.lock() {
            guard.skipped_version = Some(trimmed);
        }
        let snapshot = self.snapshot(app);
        self.emit_state(app);
        events::refresh_tray(app);
        Ok(snapshot)
    }

    fn emit_state(&self, app: &AppHandle) {
        let snapshot = self.snapshot(app);
        events::update_state(app, snapshot);
    }
}

pub fn spawn_startup_auto_check(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(AUTO_CHECK_STARTUP_DELAY_SECS)).await;
        if app.state::<lifecycle::Shutdown>().started() {
            return;
        }
        let mgr = app.state::<UpdateManager>().inner().clone();
        let _ = mgr.check(&app, false).await;
    });
}

pub fn consume_resume_marker(data_dir: &Path) -> Option<UpdateResumeMarker> {
    consume_resume_marker_at(data_dir, now_unix_secs())
}

fn consume_resume_marker_at(data_dir: &Path, now: u64) -> Option<UpdateResumeMarker> {
    let path = data_dir.join(RESUME_MARKER_FILE);
    let raw = fs::read(&path).ok()?;
    let _ = fs::remove_file(&path);
    let marker: UpdateResumeMarker = serde_json::from_slice(&raw).ok()?;
    if now.saturating_sub(marker.created_at) > RESUME_MARKER_TTL_SECS {
        return None;
    }
    Some(marker)
}

fn write_resume_marker(data_dir: &Path, marker: &UpdateResumeMarker) -> io::Result<()> {
    fs::create_dir_all(data_dir)?;
    let mut temp = NamedTempFile::new_in(data_dir)?;
    serde_json::to_writer_pretty(temp.as_file_mut(), marker)?;
    temp.write_all(b"\n")?;
    temp.as_file().sync_all()?;
    temp.persist(data_dir.join(RESUME_MARKER_FILE))
        .map_err(|err| err.error)?;
    Ok(())
}

fn remove_resume_marker(data_dir: &Path) {
    let _ = fs::remove_file(data_dir.join(RESUME_MARKER_FILE));
}

fn valid_target(app: &AppHandle, version: &str) -> bool {
    strictly_newer(&app.package_info().version.to_string(), version)
}

fn is_pubkey_configured(app: &AppHandle) -> bool {
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|cfg| cfg.get("pubkey"))
        .and_then(|val| val.as_str())
        .is_some_and(|key| !key.trim().is_empty())
}

fn is_install_supported(pubkey_configured: bool) -> bool {
    if !pubkey_configured {
        return false;
    }
    if cfg!(debug_assertions) {
        return std::env::var_os("AGENTPROXYHUB_ALLOW_DEV_UPDATER").is_some();
    }
    true
}

fn resolve_local_proxy_port(app: &AppHandle) -> Option<u16> {
    let status = app.state::<CoreManager>().status().ok()?;
    if !status.running {
        return None;
    }
    let dir = crate::data_dir(app).ok()?;
    let cfg = settings::load(&dir).ok()?;
    cfg.subscription_url.as_ref()?;
    Some(status.mixed_port)
}

fn persist_check_metadata(
    dir: &Path,
    checked_at: u64,
    updated_skipped: Option<Option<String>>,
) -> io::Result<()> {
    crate::application::config::update(dir, |cfg| {
        cfg.last_update_check_at = Some(checked_at);
        if let Some(skipped) = updated_skipped {
            cfg.skipped_update_version = skipped;
        }
    })
}

fn should_auto_check(last_checked_at: Option<u64>, now: u64) -> bool {
    match last_checked_at {
        None => true,
        Some(prev) => now.saturating_sub(prev) >= AUTO_CHECK_INTERVAL_SECS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update_handoff::sha256_bytes;
    use tauri_plugin_updater::Error as UpdaterError;

    #[test]
    fn resume_marker_writes_and_consumes_once_within_ttl() {
        let dir = tempfile::tempdir().unwrap();
        let marker = UpdateResumeMarker {
            resume_core: true,
            show_window: true,
            from_version: "2.1.2".into(),
            to_version: "2.2.0".into(),
            created_at: 1_700_000_000,
        };
        write_resume_marker(dir.path(), &marker).unwrap();

        let consumed = consume_resume_marker_at(dir.path(), 1_700_000_060);
        assert_eq!(consumed, Some(marker));
        assert_eq!(consume_resume_marker_at(dir.path(), 1_700_000_065), None);
    }

    #[test]
    fn stale_resume_marker_is_discarded_and_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let marker = UpdateResumeMarker {
            resume_core: true,
            show_window: true,
            from_version: "2.1.2".into(),
            to_version: "2.2.0".into(),
            created_at: 1_700_000_000,
        };
        write_resume_marker(dir.path(), &marker).unwrap();

        let consumed =
            consume_resume_marker_at(dir.path(), 1_700_000_000 + RESUME_MARKER_TTL_SECS + 1);
        assert_eq!(consumed, None);
        assert!(!dir.path().join(RESUME_MARKER_FILE).exists());
    }

    #[test]
    fn stage_verified_installer_writes_file_and_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let metadata = UpdateMetadata {
            version: "2.3.0".into(),
            current_version: "2.2.1".into(),
            pub_date: Some("2026-12-22T00:00:00Z".into()),
            notes: "test notes".into(),
            network_route: UpdateNetworkRoute::Direct,
            release_url: format!("{RELEASE_TAG_URL_PREFIX}2.3.0"),
        };
        let payload = b"fake-nsis-payload";
        let staged = stage_verified_installer(dir.path(), &metadata, payload).unwrap();
        assert!(staged.path.is_file());
        assert_eq!(staged.size_bytes, payload.len() as u64);
        assert_eq!(staged.sha256, sha256_bytes(payload));

        let record = read_pending_record(dir.path()).unwrap();
        assert_eq!(record.version, "2.3.0");
        assert_eq!(record.sha256, staged.sha256);
        assert!(!record.install_on_exit);
    }

    #[test]
    fn auto_check_throttle_enforces_24h_interval() {
        let base = 1_700_000_000;
        assert!(should_auto_check(None, base));
        assert!(!should_auto_check(Some(base), base + 3600));
        assert!(!should_auto_check(
            Some(base),
            base + AUTO_CHECK_INTERVAL_SECS - 1
        ));
        assert!(should_auto_check(
            Some(base),
            base + AUTO_CHECK_INTERVAL_SECS
        ));
    }

    #[test]
    fn release_url_validation_only_allows_official_repo_releases() {
        assert!(validate_release_url(RELEASES_URL).is_ok());
        assert!(validate_release_url(
            "https://github.com/UDisLying/AgentProxyHub/releases/tag/v2.2.0"
        )
        .is_ok());

        for bad in [
            "https://evil.example.com/releases",
            "javascript:alert(1)",
            "file:///C:/Windows/System32/cmd.exe",
            "https://github.com/UDisLying/AgentProxyHub/releases/tag/v2.2.0 && calc",
        ] {
            assert!(validate_release_url(bad).is_err(), "should reject {bad}");
        }
    }

    #[test]
    fn formats_signature_and_network_errors_clearly() {
        let sig_err = format_updater_error(&UpdaterError::MissingSignedVersion, None);
        assert!(sig_err.contains("数字签名校验未通过"));

        let missing_manifest = format_updater_error(
            &UpdaterError::ReleaseNotFound,
            Some(UpdateNetworkRoute::LocalProxy),
        );
        assert!(missing_manifest.contains("latest.json"));
        assert!(missing_manifest.contains("通过本地代理"));
    }
}
