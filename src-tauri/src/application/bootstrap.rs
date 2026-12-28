use crate::{
    adapters::storage::settings,
    adapters::storage::{config, legacy},
    application::agents,
};
use std::{fs, io, path::Path};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDRETRY, MB_ICONERROR, MB_RETRYCANCEL, MB_TOPMOST,
};

fn validate(root: &Path) -> io::Result<()> {
    if fs::read(root.join("v3/schema"))? != b"3" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "不支持的配置版本",
        ));
    }
    settings::load(root)?;
    agents::read(root)?;
    Ok(())
}

pub(crate) fn prepare(root: &Path) -> io::Result<()> {
    fs::create_dir_all(root)?;
    let current = root.join("v3");
    let marker = root.join(".initialized-v3");
    if !current.try_exists()? && !marker.try_exists()? {
        let (settings, agents) = legacy::load(root)?;
        let stage = tempfile::Builder::new()
            .prefix(".migrate-")
            .tempdir_in(root)?;
        let staged = stage.path().join("v3");
        fs::create_dir_all(staged.join("config"))?;
        fs::create_dir_all(staged.join("runtime"))?;
        fs::write(staged.join("schema"), b"3")?;
        settings::save(stage.path(), &settings)?;
        agents::write(stage.path(), &agents)?;
        validate(stage.path())?;
        // Same volume, no partial tree becomes visible on an interrupted import.
        fs::rename(staged, &current)?;
    }
    validate(root)?;
    if !marker.try_exists()? {
        config::persist(&marker, &3)?;
    }
    Ok(())
}

pub fn initialize(app: &tauri::AppHandle) {
    loop {
        match crate::data_dir(app)
            .and_then(|dir| prepare(&dir).map_err(|e| format!("{}\n{}", dir.display(), e)))
        {
            Ok(()) => return,
            Err(err) => {
                let msg: Vec<u16> = format!(
                    "配置初始化失败。请检查配置文件及目录权限，修复后重试。取消将退出。\n{err}"
                )
                .encode_utf16()
                .chain([0])
                .collect();
                let title: Vec<u16> = "AgentProxyHub · 配置恢复"
                    .encode_utf16()
                    .chain([0])
                    .collect();
                let choice = unsafe {
                    MessageBoxW(
                        std::ptr::null_mut(),
                        msg.as_ptr(),
                        title.as_ptr(),
                        MB_RETRYCANCEL | MB_ICONERROR | MB_TOPMOST,
                    )
                };
                if choice != IDRETRY {
                    std::process::exit(1);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::storage::paths;

    #[test]
    fn one_way_import_is_idempotent_and_preserves_empty_lists() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("agents.json"), "[]").unwrap();
        fs::write(root.join("settings.json"), r#"{"mixedPort":12457}"#).unwrap();
        fs::create_dir(root.join(".migrate-interrupted")).unwrap();
        prepare(root).unwrap();
        assert_eq!(settings::load(root).unwrap().mixed_port, 12457);
        assert!(agents::read(root).unwrap().is_empty());
        crate::application::config::update(root, |s| s.mixed_port = 17890).unwrap();
        fs::write(root.join("settings.json"), "invalid old data").unwrap();
        prepare(root).unwrap();
        assert_eq!(settings::load(root).unwrap().mixed_port, 17890);
        fs::remove_file(paths::config(root).join("agents.json")).unwrap();
        assert!(prepare(root).is_err());
        assert!(!paths::config(root).join("agents.json").exists());
    }

    #[test]
    fn corrupt_legacy_never_publishes_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("agents.json"), "{").unwrap();
        assert!(prepare(root).is_err());
        assert!(!root.join("v3").exists());
        assert!(!root.join("settings.json").exists());
        fs::write(root.join("agents.json"), "[]").unwrap();
        prepare(root).unwrap();
        assert!(!root.join("settings.json").exists());
    }

    #[test]
    fn concurrent_updates_read_the_latest_committed_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("agents.json"), "[]").unwrap();
        prepare(root).unwrap();
        std::thread::scope(|s| {
            s.spawn(|| crate::application::config::update(root, |v| v.mixed_port = 19876).unwrap());
            s.spawn(|| {
                crate::application::config::update(root, |v| v.last_update_check_at = Some(123))
                    .unwrap()
            });
        });
        let saved = settings::load(root).unwrap();
        assert_eq!(
            (saved.mixed_port, saved.last_update_check_at),
            (19876, Some(123))
        );
    }

    #[test]
    fn yaml_only_and_incomplete_marker_recovery_are_one_way() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("agents.json"), "[]").unwrap();
        let sample = format!(
            "proxy-providers:\n  jms-2:\n    url: https://{}.invalid/test\n",
            "sample"
        );
        fs::write(root.join("config.yaml"), sample).unwrap();
        prepare(root).unwrap();
        let imported = settings::load(root).unwrap();
        assert!(imported.subscription_url.is_some());
        let view = serde_json::to_string(&imported.to_public()).unwrap();
        assert!(!view.contains("/test"));
        fs::remove_file(root.join(".initialized-v3")).unwrap();
        fs::write(root.join("config.yaml"), "invalid: [").unwrap();
        prepare(root).unwrap();
        assert!(root.join(".initialized-v3").is_file());
        assert_eq!(
            settings::load(root).unwrap().subscription_url,
            imported.subscription_url
        );
    }

    #[test]
    fn broken_json_never_falls_back_to_yaml_and_blocked_marker_cannot_publish() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("agents.json"), "[]").unwrap();
        fs::write(root.join("settings.json"), "{").unwrap();
        fs::write(root.join("config.yaml"), "{}").unwrap();
        assert!(prepare(root).is_err());
        assert!(!root.join("v3").exists());
        fs::write(root.join("settings.json"), "{}").unwrap();
        fs::create_dir(root.join(".initialized-v3")).unwrap();
        assert!(prepare(root).is_err());
        assert!(!root.join("v3").exists());
    }
}
