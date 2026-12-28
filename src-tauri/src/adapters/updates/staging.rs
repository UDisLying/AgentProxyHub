use crate::{
    application::updates::{UpdateMetadata, RELEASES_URL, RELEASE_TAG_URL_PREFIX},
    update_handoff::{
        clear_pending_artifacts, now_unix_secs, pending_dir, read_pending_record, sha256_bytes,
        sha256_file, strictly_newer, write_pending_record, HandoffMode, PendingUpdateRecord,
        HELPER_EXE_NAME,
    },
};
use std::{
    env, fs,
    io::{self, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
};
use tempfile::NamedTempFile;
use windows_sys::Win32::{
    System::Threading::{
        CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, DETACHED_PROCESS,
    },
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};

#[derive(Clone, Debug)]
pub(crate) struct StagedInstaller {
    pub(crate) path: PathBuf,
    pub(crate) sha256: String,
    pub(crate) size_bytes: u64,
}

fn installer_path(root: &Path, version: &str) -> PathBuf {
    pending_dir(root)
        .join(version)
        .join(format!("AgentProxyHub_{version}_x64-setup.exe"))
}

pub(crate) fn restore_staged(root: &Path, current: &str) -> Option<(PendingUpdateRecord, PathBuf)> {
    let record = read_pending_record(root)?;
    if strictly_newer(current, &record.version) {
        let expected = installer_path(root, &record.version);
        if expected == Path::new(&record.installer_path)
            && expected.is_file()
            && sha256_file(&expected).is_ok_and(|hash| hash.eq_ignore_ascii_case(&record.sha256))
        {
            return Some((record, expected));
        }
    }
    clear_pending_artifacts(root);
    None
}

pub(crate) fn still_pending(
    root: &Path,
    current: &str,
    version: &str,
    staged: &StagedInstaller,
    mode: HandoffMode,
) -> bool {
    strictly_newer(current, version)
        && installer_path(root, version) == staged.path
        && read_pending_record(root).is_some_and(|record| {
            record.version == version
                && record.sha256.eq_ignore_ascii_case(&staged.sha256)
                && Path::new(&record.installer_path) == staged.path
                && (!matches!(mode, HandoffMode::SilentOnExit) || record.install_on_exit)
        })
}

pub(crate) fn stage_verified_installer(
    data_dir: &Path,
    metadata: &UpdateMetadata,
    bytes: &[u8],
) -> io::Result<StagedInstaller> {
    if !strictly_newer(&metadata.current_version, &metadata.version) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "安装包版本无效。",
        ));
    }
    clear_pending_artifacts(data_dir);
    let version_dir = pending_dir(data_dir).join(&metadata.version);
    fs::create_dir_all(&version_dir)?;

    let target_path = installer_path(data_dir, &metadata.version);

    let mut temp = NamedTempFile::new_in(&version_dir)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(&target_path).map_err(|err| err.error)?;

    let sha256 = sha256_bytes(bytes);
    let size_bytes = bytes.len() as u64;
    let record = PendingUpdateRecord {
        version: metadata.version.clone(),
        current_version: metadata.current_version.clone(),
        installer_path: target_path.to_string_lossy().into_owned(),
        sha256: sha256.clone(),
        size_bytes,
        notes: metadata.notes.clone(),
        pub_date: metadata.pub_date.clone(),
        release_url: metadata.release_url.clone(),
        install_on_exit: false,
        downloaded_at: now_unix_secs(),
    };
    write_pending_record(data_dir, &record)?;

    Ok(StagedInstaller {
        path: target_path,
        sha256,
        size_bytes,
    })
}

pub(crate) fn verify_staged_and_prepare_helper(
    staged: &StagedInstaller,
    current_exe: &Path,
) -> Result<PathBuf, String> {
    if !staged.path.is_file() {
        return Err("已下载的安装包不存在，请重新检查并下载更新。".to_owned());
    }
    let actual_hash =
        sha256_file(&staged.path).map_err(|err| format!("读取本地安装包校验和失败：{err}"))?;
    if !actual_hash.eq_ignore_ascii_case(&staged.sha256) {
        return Err("本地缓存的安装包校验和不一致，请重新下载更新。".to_owned());
    }

    let helper_src = find_helper_binary(current_exe).ok_or_else(|| {
        format!("未找到更新交接程序（{HELPER_EXE_NAME}），请前往 GitHub Releases 手动下载安装。")
    })?;

    let temp_dir = env::temp_dir().join("AgentProxyHub-Updater");
    fs::create_dir_all(&temp_dir).map_err(|err| format!("创建临时更新目录失败：{err}"))?;
    let temp_helper = temp_dir.join(format!(
        "aph-updater-{}-{}.exe",
        std::process::id(),
        now_unix_secs()
    ));
    fs::copy(&helper_src, &temp_helper).map_err(|err| format!("准备更新交接程序失败：{err}"))?;
    Ok(temp_helper)
}

fn find_helper_binary(current_exe: &Path) -> Option<PathBuf> {
    let parent = current_exe.parent()?;
    let direct = parent.join(HELPER_EXE_NAME);
    if direct.is_file() {
        return Some(direct);
    }
    None
}

pub(crate) fn spawn_detached_helper(
    helper_exe: &Path,
    wait_pid: u32,
    staged: &StagedInstaller,
    app_exe: &Path,
    data_dir: &Path,
    version: &str,
    mode: HandoffMode,
) -> io::Result<()> {
    if !still_pending(data_dir, env!("CARGO_PKG_VERSION"), version, staged, mode) {
        return Err(io::Error::other("更新交接目标版本已失效。"));
    }
    let args = [
        "--wait-pid".to_owned(),
        wait_pid.to_string(),
        "--installer".to_owned(),
        staged.path.to_string_lossy().into_owned(),
        "--sha256".to_owned(),
        staged.sha256.clone(),
        "--app-exe".to_owned(),
        app_exe.to_string_lossy().into_owned(),
        "--data-dir".to_owned(),
        data_dir.to_string_lossy().into_owned(),
        "--version".to_owned(),
        version.to_owned(),
        "--mode".to_owned(),
        mode.as_arg().to_owned(),
    ];

    let flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW;
    let first = Command::new(helper_exe)
        .args(&args)
        .creation_flags(flags | CREATE_BREAKAWAY_FROM_JOB)
        .spawn();
    match first {
        Ok(_) => Ok(()),
        Err(_) => {
            Command::new(helper_exe)
                .args(&args)
                .creation_flags(flags)
                .spawn()?;
            Ok(())
        }
    }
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

pub(crate) fn validate_release_url(url: &str) -> io::Result<()> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::updates::UpdateNetworkRoute;

    #[test]
    fn offline_start_and_queued_installs_recheck_the_release_and_disk_record() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let metadata = UpdateMetadata {
            version: "3.10.0".into(),
            current_version: "3.9.0".into(),
            pub_date: None,
            notes: String::new(),
            network_route: UpdateNetworkRoute::Direct,
            release_url: RELEASES_URL.into(),
        };
        let staged = stage_verified_installer(root, &metadata, b"fixture only").unwrap();
        let (mut record, _) = restore_staged(root, "3.9.0").unwrap();
        let queued =
            |from: &str| still_pending(root, from, "3.10.0", &staged, HandoffMode::SilentOnExit);
        assert!(!queued("3.9.0"));
        record.install_on_exit = true;
        write_pending_record(root, &record).unwrap();
        assert!(queued("3.9.0"));
        assert!(!queued("3.10.0"));
        assert!(!queued("4.0.0"));
        record.version = "4.0.0".into();
        write_pending_record(root, &record).unwrap();
        assert!(!queued("3.9.0"));
        assert!(restore_staged(root, "3.9.0").is_none());
        stage_verified_installer(root, &metadata, b"fixture only").unwrap();
        assert!(restore_staged(root, "3.10.0").is_none());
        assert!(read_pending_record(root).is_none());
    }
}
