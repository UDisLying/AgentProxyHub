use crate::{
    core_manager::CoreManager,
    settings,
    single_instance::SingleInstanceHolder,
    tray::{self, ShutdownMode},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    ptr::{null, null_mut},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{ipc::Channel, AppHandle, Emitter, Manager, Url};
use tauri_plugin_updater::{Error as UpdaterError, Update, UpdaterExt};
use tempfile::NamedTempFile;
use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

pub const RELEASES_URL: &str = "https://github.com/UDisLying/AgentProxyHub/releases";
const RELEASE_TAG_URL_PREFIX: &str = "https://github.com/UDisLying/AgentProxyHub/releases/tag/v";
const RESUME_MARKER_FILE: &str = "update-resume.json";
const AUTO_CHECK_STARTUP_DELAY_SECS: u64 = 15;
const AUTO_CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;
const RESUME_MARKER_TTL_SECS: u64 = 5 * 60;
const CHECK_TIMEOUT_SECS: u64 = 15;
const DOWNLOAD_TIMEOUT_SECS: u64 = 300;
const UPDATE_EVENT_NAME: &str = "update-state-changed";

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
    update: Update,
    metadata: UpdateMetadata,
    bytes: Option<Arc<Vec<u8>>>,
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

    pub async fn check(&self, app: &AppHandle, manual: bool) -> Result<UpdateState, String> {
        if app.state::<tray::Shutdown>().started() {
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
        let check_result = run_dual_path_check(app, local_proxy_port).await;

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
                let _ = persist_check_metadata(&dir, checked_at, manual.then_some(next_skipped.clone()));

                {
                    let mut guard = self.inner.lock().map_err(|err| err.to_string())?;
                    let keep_cached = guard.pending.as_ref().is_some_and(|prev| {
                        prev.metadata.version == metadata.version && prev.bytes.is_some()
                    });
                    if keep_cached {
                        if let Some(prev) = guard.pending.as_mut() {
                            prev.metadata = metadata;
                            prev.update = update;
                        }
                        guard.phase = UpdatePhase::ReadyToInstall;
                    } else {
                        guard.pending = Some(PendingUpdate {
                            update,
                            metadata,
                            bytes: None,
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
                tray::refresh(app);
                Ok(snapshot)
            }
            Ok(None) => {
                let _ = persist_check_metadata(&dir, checked_at, None);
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
                tray::refresh(app);
                Ok(snapshot)
            }
            Err(message) => {
                {
                    let mut guard = self.inner.lock().map_err(|err| err.to_string())?;
                    guard.phase = if manual {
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
        if app.state::<tray::Shutdown>().started() {
            return Err("AgentProxyHub 正在退出。".to_owned());
        }
        let pubkey_configured = is_pubkey_configured(app);
        if !pubkey_configured {
            return Err(
                "当前构建尚未配置更新验签公钥（plugins.updater.pubkey），无法执行应用内下载验签。"
                    .to_owned(),
            );
        }

        let mut target_update = {
            let mut guard = self.inner.lock().map_err(|err| err.to_string())?;
            if guard.phase == UpdatePhase::Downloading {
                return Err("正在下载更新，请稍候。".to_owned());
            }
            if guard.phase == UpdatePhase::Installing {
                return Err("正在安装更新，请勿重复操作。".to_owned());
            }
            let (already_cached_len, cloned_update) = {
                let Some(pending) = guard.pending.as_ref() else {
                    return Err("当前没有可下载的更新，请先检查更新。".to_owned());
                };
                (
                    pending.bytes.as_ref().map(|b| b.len() as u64),
                    pending.update.clone(),
                )
            };
            if let Some(total) = already_cached_len {
                guard.phase = UpdatePhase::ReadyToInstall;
                let _ = on_progress.send(UpdateProgressEvent {
                    downloaded_bytes: total,
                    total_bytes: Some(total),
                    finished: true,
                });
                drop(guard);
                return Ok(self.snapshot(app));
            }
            guard.phase = UpdatePhase::Downloading;
            guard.downloaded_bytes = 0;
            guard.total_bytes = None;
            guard.error = None;
            cloned_update
        };
        self.emit_state(app);

        target_update.timeout = Some(Duration::from_secs(DOWNLOAD_TIMEOUT_SECS));
        let local_proxy_port = resolve_local_proxy_port(app);

        let download_result = run_dual_path_download(
            target_update,
            local_proxy_port,
            &self.inner,
            &on_progress,
        )
        .await;

        match download_result {
            Ok((bytes, route)) => {
                let total = bytes.len() as u64;
                {
                    let mut guard = self.inner.lock().map_err(|err| err.to_string())?;
                    if let Some(pending) = guard.pending.as_mut() {
                        pending.bytes = Some(Arc::new(bytes));
                        pending.metadata.network_route = route;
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
                Ok(snapshot)
            }
            Err(message) => {
                {
                    let mut guard = self.inner.lock().map_err(|err| err.to_string())?;
                    guard.phase = UpdatePhase::Error;
                    guard.error = Some(message.clone());
                }
                self.emit_state(app);
                Err(message)
            }
        }
    }

    pub async fn install(&self, app: &AppHandle, mode: ShutdownMode) -> Result<(), String> {
        let pubkey_configured = is_pubkey_configured(app);
        if !is_install_supported(pubkey_configured) {
            return Err(
                "开发调试态或未配置验签公钥的构建不支持原地覆盖安装，请使用正式安装包版本。"
                    .to_owned(),
            );
        }

        let (update, bytes, target_version) = {
            let mut guard = self.inner.lock().map_err(|err| err.to_string())?;
            if guard.phase == UpdatePhase::Installing {
                return Err("正在安装更新，请稍候。".to_owned());
            }
            let (cloned_update, bytes, version) = {
                let Some(pending) = guard.pending.as_ref() else {
                    return Err("未找到已下载的更新包，请重新检查并下载。".to_owned());
                };
                let Some(bytes) = pending.bytes.clone() else {
                    return Err("更新包尚未下载完成，请先下载更新。".to_owned());
                };
                (
                    pending.update.clone(),
                    bytes,
                    pending.metadata.version.clone(),
                )
            };
            guard.phase = UpdatePhase::Installing;
            guard.error = None;
            (cloned_update, bytes, version)
        };
        self.emit_state(app);

        // Step 1: Verify cryptographic signature BEFORE disrupting running proxy or agents.
        if let Err(err) = update.verify(&bytes) {
            let message = format_updater_error(&err, None);
            if let Ok(mut guard) = self.inner.lock() {
                if let Some(pending) = guard.pending.as_mut() {
                    pending.bytes = None;
                }
                guard.phase = UpdatePhase::Error;
                guard.error = Some(message.clone());
            }
            self.emit_state(app);
            return Err(message);
        }

        // Step 2: Persist one-shot post-update restore marker if core is running.
        let dir = crate::data_dir(app)?;
        let core_was_running = app
            .state::<CoreManager>()
            .status()
            .map(|s| s.running)
            .unwrap_or(false);
        let marker = UpdateResumeMarker {
            resume_core: core_was_running,
            show_window: true,
            from_version: app.package_info().version.to_string(),
            to_version: target_version,
            created_at: now_unix_secs(),
        };
        let _ = write_resume_marker(&dir, &marker);

        // Step 3: Stop monitor, optional managed agents, ProxyLane host, and mihomo core
        // to unlock all executables in the installation directory.
        let app_for_install = app.clone();
        let dir_for_cleanup = dir.clone();
        let install_res = tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
            if let Err(err) = tray::shutdown_for_update(&app_for_install, mode) {
                remove_resume_marker(&dir_for_cleanup);
                return Err(format!("安装前停止服务失败：{err}"));
            }

            // Release the named single-instance mutex right before invoking NSIS so the
            // relaunched updated process will never race against this exiting process.
            app_for_install.state::<SingleInstanceHolder>().release();

            if let Err(err) = update.install(&*bytes) {
                tray::restore_running_after_update_failure(&app_for_install);
                remove_resume_marker(&dir_for_cleanup);
                return Err(format_updater_error(&err, None));
            }
            Ok(())
        })
        .await
        .map_err(|err| err.to_string())?;

        if let Err(message) = install_res {
            if let Ok(mut guard) = self.inner.lock() {
                guard.phase = UpdatePhase::Error;
                guard.error = Some(message.clone());
            }
            self.emit_state(app);
            return Err(message);
        }
        Ok(())
    }

    pub fn skip_version(&self, app: &AppHandle, version: String) -> Result<UpdateState, String> {
        let trimmed = version.trim().to_owned();
        if trimmed.is_empty() {
            return Err("版本号不能为空。".to_owned());
        }
        let dir = crate::data_dir(app)?;
        let mut cfg = settings::load(&dir).map_err(|err| err.to_string())?;
        cfg.skipped_update_version = Some(trimmed.clone());
        settings::save(&dir, &cfg).map_err(|err| err.to_string())?;

        if let Ok(mut guard) = self.inner.lock() {
            guard.skipped_version = Some(trimmed);
        }
        let snapshot = self.snapshot(app);
        self.emit_state(app);
        tray::refresh(app);
        Ok(snapshot)
    }

    fn emit_state(&self, app: &AppHandle) {
        let snapshot = self.snapshot(app);
        let _ = app.emit(UPDATE_EVENT_NAME, snapshot);
    }
}

pub fn spawn_startup_auto_check(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(AUTO_CHECK_STARTUP_DELAY_SECS)).await;
        if app.state::<tray::Shutdown>().started() {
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

pub fn open_release_page(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    validate_release_url(trimmed).map_err(|err| err.to_string())?;
    let wide_verb: Vec<u16> = "open".encode_utf16().chain([0]).collect();
    let wide_url: Vec<u16> = trimmed.encode_utf16().chain([0]).collect();
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            wide_verb.as_ptr(),
            wide_url.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if (result as isize) <= 32 {
        return Err("无法打开系统默认浏览器，请手动访问仓库 Releases 页面。".to_owned());
    }
    Ok(())
}

fn validate_release_url(url: &str) -> io::Result<()> {
    let valid = (url == RELEASES_URL || url.starts_with(RELEASE_TAG_URL_PREFIX))
        && !url.chars().any(|ch| ch.is_whitespace() || ch.is_control());
    if !valid {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "仅允许打开 AgentProxyHub 官方 GitHub Releases 页面。",
        ));
    }
    Ok(())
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

async fn run_dual_path_check(
    app: &AppHandle,
    local_proxy_port: Option<u16>,
) -> Result<Option<(Update, UpdateNetworkRoute)>, String> {
    let mut proxy_error: Option<String> = None;

    if let Some(port) = local_proxy_port {
        if let Ok(proxy_url) = Url::parse(&format!("http://127.0.0.1:{port}")) {
            let updater = app
                .updater_builder()
                .proxy(proxy_url)
                .timeout(Duration::from_secs(CHECK_TIMEOUT_SECS))
                .build();
            match updater {
                Ok(client) => match client.check().await {
                    Ok(Some(update)) => {
                        return Ok(Some((update, UpdateNetworkRoute::LocalProxy)));
                    }
                    Ok(None) => return Ok(None),
                    Err(err) => {
                        if !is_fallback_worthy_error(&err) {
                            return Err(format_updater_error(&err, Some(UpdateNetworkRoute::LocalProxy)));
                        }
                        proxy_error = Some(format_updater_error(
                            &err,
                            Some(UpdateNetworkRoute::LocalProxy),
                        ));
                    }
                },
                Err(err) => {
                    proxy_error = Some(format_updater_error(
                        &err,
                        Some(UpdateNetworkRoute::LocalProxy),
                    ));
                }
            }
        }
    }

    let direct_updater = app
        .updater_builder()
        .timeout(Duration::from_secs(CHECK_TIMEOUT_SECS))
        .build()
        .map_err(|err| format_updater_error(&err, Some(UpdateNetworkRoute::Direct)))?;

    match direct_updater.check().await {
        Ok(Some(update)) => Ok(Some((update, UpdateNetworkRoute::Direct))),
        Ok(None) => Ok(None),
        Err(err) => {
            let direct_msg = format_updater_error(&err, Some(UpdateNetworkRoute::Direct));
            if let Some(first_err) = proxy_error {
                Err(format!(
                    "本地代理与直连检查均失败。代理：{first_err}；直连：{direct_msg}"
                ))
            } else {
                Err(direct_msg)
            }
        }
    }
}

async fn run_dual_path_download(
    mut update: Update,
    local_proxy_port: Option<u16>,
    shared_state: &Arc<Mutex<InnerState>>,
    on_progress: &Channel<UpdateProgressEvent>,
) -> Result<(Vec<u8>, UpdateNetworkRoute), String> {
    let initial_route = if let Some(port) = local_proxy_port {
        update.proxy = Url::parse(&format!("http://127.0.0.1:{port}")).ok();
        UpdateNetworkRoute::LocalProxy
    } else {
        update.proxy = None;
        UpdateNetworkRoute::Direct
    };

    match download_once(&update, shared_state, on_progress).await {
        Ok(bytes) => Ok((bytes, initial_route)),
        Err(err) if initial_route == UpdateNetworkRoute::LocalProxy && is_fallback_worthy_error(&err) => {
            let proxy_msg = format_updater_error(&err, Some(UpdateNetworkRoute::LocalProxy));
            update.proxy = None;
            if let Ok(mut guard) = shared_state.lock() {
                guard.downloaded_bytes = 0;
                guard.total_bytes = None;
            }
            match download_once(&update, shared_state, on_progress).await {
                Ok(bytes) => Ok((bytes, UpdateNetworkRoute::Direct)),
                Err(direct_err) => {
                    let direct_msg = format_updater_error(&direct_err, Some(UpdateNetworkRoute::Direct));
                    Err(format!(
                        "本地代理与直连下载均失败。代理：{proxy_msg}；直连：{direct_msg}"
                    ))
                }
            }
        }
        Err(err) => Err(format_updater_error(&err, Some(initial_route))),
    }
}

async fn download_once(
    update: &Update,
    shared_state: &Arc<Mutex<InnerState>>,
    on_progress: &Channel<UpdateProgressEvent>,
) -> tauri_plugin_updater::Result<Vec<u8>> {
    let mut downloaded: u64 = 0;
    let mut last_reported: u64 = 0;
    update
        .download(
            |chunk_len, total| {
                downloaded = downloaded.saturating_add(chunk_len as u64);
                let should_report =
                    downloaded.saturating_sub(last_reported) >= 128 * 1024 || total == Some(downloaded);
                if should_report {
                    last_reported = downloaded;
                    if let Ok(mut guard) = shared_state.lock() {
                        guard.downloaded_bytes = downloaded;
                        guard.total_bytes = total;
                    }
                    let _ = on_progress.send(UpdateProgressEvent {
                        downloaded_bytes: downloaded,
                        total_bytes: total,
                        finished: false,
                    });
                }
            },
            || {},
        )
        .await
}

fn is_fallback_worthy_error(err: &UpdaterError) -> bool {
    matches!(
        err,
        UpdaterError::Reqwest(_) | UpdaterError::Network(_) | UpdaterError::ReleaseNotFound
    )
}

fn format_updater_error(err: &UpdaterError, route: Option<UpdateNetworkRoute>) -> String {
    let route_hint = match route {
        Some(UpdateNetworkRoute::LocalProxy) => "（通过本地代理）",
        Some(UpdateNetworkRoute::Direct) => "（直连）",
        None => "",
    };
    match err {
        UpdaterError::Minisign(_)
        | UpdaterError::Base64(_)
        | UpdaterError::SignatureUtf8(_)
        | UpdaterError::SignedVersionMismatch { .. }
        | UpdaterError::MissingSignedVersion => {
            format!("安装包数字签名校验未通过，已中止安装：{err}")
        }
        UpdaterError::ReleaseNotFound => {
            format!("未能获取最新版本的更新清单（latest.json）{route_hint}，可能最新 Release 尚未包含应用内更新元数据或网络被拦截。")
        }
        UpdaterError::Reqwest(_) | UpdaterError::Network(_) => {
            format!("访问 GitHub 更新源失败{route_hint}：{err}")
        }
        UpdaterError::TargetNotFound(_) | UpdaterError::TargetsNotFound(_) => {
            "更新清单中未找到适配当前 Windows x64 平台的安装包。".to_owned()
        }
        _ => format!("更新操作失败{route_hint}：{err}"),
    }
}

fn persist_check_metadata(
    dir: &Path,
    checked_at: u64,
    updated_skipped: Option<Option<String>>,
) -> io::Result<()> {
    let mut cfg = settings::load(dir)?;
    cfg.last_update_check_at = Some(checked_at);
    if let Some(skipped) = updated_skipped {
        cfg.skipped_update_version = skipped;
    }
    settings::save(dir, &cfg)
}

fn should_auto_check(last_checked_at: Option<u64>, now: u64) -> bool {
    match last_checked_at {
        None => true,
        Some(prev) => now.saturating_sub(prev) >= AUTO_CHECK_INTERVAL_SECS,
    }
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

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

        let consumed = consume_resume_marker_at(dir.path(), 1_700_000_000 + RESUME_MARKER_TTL_SECS + 1);
        assert_eq!(consumed, None);
        assert!(!dir.path().join(RESUME_MARKER_FILE).exists());
    }

    #[test]
    fn auto_check_throttle_enforces_24h_interval() {
        let base = 1_700_000_000;
        assert!(should_auto_check(None, base));
        assert!(!should_auto_check(Some(base), base + 3600));
        assert!(!should_auto_check(Some(base), base + AUTO_CHECK_INTERVAL_SECS - 1));
        assert!(should_auto_check(Some(base), base + AUTO_CHECK_INTERVAL_SECS));
    }

    #[test]
    fn release_url_validation_only_allows_official_repo_releases() {
        assert!(validate_release_url(RELEASES_URL).is_ok());
        assert!(validate_release_url("https://github.com/UDisLying/AgentProxyHub/releases/tag/v2.2.0").is_ok());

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
