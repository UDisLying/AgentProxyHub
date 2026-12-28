use crate::application::updates::UpdateNetworkRoute;
use std::time::Duration;
use tauri::{AppHandle, Url};
use tauri_plugin_updater::{Error as UpdaterError, Update, UpdaterExt};
const CHECK_TIMEOUT_SECS: u64 = 15;

pub(crate) async fn run_dual_path_check(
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
                            return Err(format_updater_error(
                                &err,
                                Some(UpdateNetworkRoute::LocalProxy),
                            ));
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

pub(crate) async fn run_dual_path_download(
    mut update: Update,
    local_proxy_port: Option<u16>,
    on_progress: &(impl Fn(u64, Option<u64>) + Sync),
) -> Result<(Vec<u8>, UpdateNetworkRoute), String> {
    let initial_route = if let Some(port) = local_proxy_port {
        update.proxy = Url::parse(&format!("http://127.0.0.1:{port}")).ok();
        UpdateNetworkRoute::LocalProxy
    } else {
        update.proxy = None;
        UpdateNetworkRoute::Direct
    };

    match download_once(&update, on_progress).await {
        Ok(bytes) => Ok((bytes, initial_route)),
        Err(err)
            if initial_route == UpdateNetworkRoute::LocalProxy
                && is_fallback_worthy_error(&err) =>
        {
            let proxy_msg = format_updater_error(&err, Some(UpdateNetworkRoute::LocalProxy));
            update.proxy = None;
            on_progress(0, None);
            match download_once(&update, on_progress).await {
                Ok(bytes) => Ok((bytes, UpdateNetworkRoute::Direct)),
                Err(direct_err) => {
                    let direct_msg =
                        format_updater_error(&direct_err, Some(UpdateNetworkRoute::Direct));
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
    on_progress: &(impl Fn(u64, Option<u64>) + Sync),
) -> tauri_plugin_updater::Result<Vec<u8>> {
    let mut downloaded: u64 = 0;
    let mut last_reported: u64 = 0;
    update
        .download(
            |chunk_len, total| {
                downloaded = downloaded.saturating_add(chunk_len as u64);
                let should_report = downloaded.saturating_sub(last_reported) >= 128 * 1024
                    || total == Some(downloaded);
                if should_report {
                    last_reported = downloaded;
                    on_progress(downloaded, total);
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

pub(crate) fn format_updater_error(
    err: &UpdaterError,
    route: Option<UpdateNetworkRoute>,
) -> String {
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
