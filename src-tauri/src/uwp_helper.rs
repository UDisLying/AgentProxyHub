use serde::Serialize;
use std::{
    collections::HashMap,
    env,
    ffi::OsString,
    fs, io,
    mem::size_of,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_CANCELLED, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
    },
    Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    },
    System::{
        Ioctl::FSCTL_GET_REPARSE_POINT,
        Registry::{
            RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER,
            KEY_READ, RRF_RT_REG_SZ,
        },
        SystemInformation::GetSystemDirectoryW,
        Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE},
        IO::DeviceIoControl,
    },
    UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
};

const IO_REPARSE_TAG_APPEXECLINK: u32 = 0x8000_001B;
const REPOSITORY_PACKAGES_KEY: &str =
    r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledUwpApp {
    pub display_name: String,
    pub package_family_name: String,
    pub package_full_name: String,
    pub aumid: String,
    pub install_location: String,
    pub executable_path: String,
    pub alias_path: Option<String>,
    pub launch_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedAppExecAlias {
    pub package_family_name: String,
    pub aumid: String,
    pub executable_path: PathBuf,
}

struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
}

pub fn validate_package(package: &str) -> io::Result<()> {
    let valid = package.rsplit_once('_').is_some_and(|(name, publisher)| {
        (3..=50).contains(&name.len())
            && name
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'.' | b'-'))
            && publisher.len() == 13
            && publisher.bytes().all(|ch| ch.is_ascii_alphanumeric())
    });
    if valid {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "请输入有效的包系列名称（PackageFamilyName）。",
    ))
}

pub fn validate_aumid(aumid: &str) -> io::Result<()> {
    let valid = aumid.split_once('!').is_some_and(|(family, app_id)| {
        validate_package(family).is_ok()
            && !app_id.is_empty()
            && app_id.len() <= 64
            && app_id
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'.' | b'-' | b'_'))
    });
    if valid {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "无效的 UWP 应用用户模型 ID（AUMID）。",
        ))
    }
}

pub fn is_app_exec_alias(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if meta.is_dir() || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) == 0 {
        return false;
    }
    resolve_app_exec_alias(path).is_some()
}

pub fn resolve_app_exec_alias(path: &Path) -> Option<ResolvedAppExecAlias> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        return None;
    }
    let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut buffer = vec![0u8; 16 * 1024];
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            handle.as_raw_handle(),
            FSCTL_GET_REPARSE_POINT,
            null(),
            0,
            buffer.as_mut_ptr().cast(),
            buffer.len() as u32,
            &mut returned,
            null_mut(),
        )
    };
    if ok == 0 || (returned as usize) < 12 {
        return None;
    }
    parse_app_exec_link_buffer(&buffer[..returned as usize])
}

fn parse_app_exec_link_buffer(data: &[u8]) -> Option<ResolvedAppExecAlias> {
    if data.len() < 12 {
        return None;
    }
    let tag = u32::from_le_bytes(data[0..4].try_into().ok()?);
    if tag != IO_REPARSE_TAG_APPEXECLINK {
        return None;
    }
    let payload_len = u16::from_le_bytes(data[4..6].try_into().ok()?) as usize;
    let payload_end = (8 + payload_len).min(data.len());
    if payload_end < 12 {
        return None;
    }
    let version = u32::from_le_bytes(data[8..12].try_into().ok()?);
    if version == 0 {
        return None;
    }
    let wide_bytes = &data[12..payload_end];
    let units: Vec<u16> = wide_bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let strings: Vec<String> = units
        .split(|&unit| unit == 0)
        .filter(|slice| !slice.is_empty())
        .map(String::from_utf16_lossy)
        .collect();
    if strings.len() < 3 {
        return None;
    }
    let package_family_name = strings[0].clone();
    let raw_aumid = strings[1].clone();
    let executable_path = PathBuf::from(&strings[2]);
    if validate_package(&package_family_name).is_err() || !executable_path.is_absolute() {
        return None;
    }
    let aumid = if validate_aumid(&raw_aumid).is_ok() {
        raw_aumid
    } else {
        String::new()
    };
    Some(ResolvedAppExecAlias {
        package_family_name,
        aumid,
        executable_path,
    })
}

pub fn list_installed_packages() -> Vec<InstalledUwpApp> {
    let subkey: Vec<u16> = REPOSITORY_PACKAGES_KEY
        .encode_utf16()
        .chain([0])
        .collect();
    let mut root: HKEY = null_mut();
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut root) };
    if status != ERROR_SUCCESS {
        return Vec::new();
    }
    let root = RegKey(root);
    let windows_apps_alias_root = env::var_os("LOCALAPPDATA")
        .map(|local| PathBuf::from(local).join(r"Microsoft\WindowsApps"));

    let mut by_family: HashMap<String, (Vec<u64>, InstalledUwpApp)> = HashMap::new();
    let mut index = 0u32;
    loop {
        let mut name_buf = [0u16; 512];
        let mut name_len = name_buf.len() as u32;
        let result = unsafe {
            RegEnumKeyExW(
                root.0,
                index,
                name_buf.as_mut_ptr(),
                &mut name_len,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        index += 1;
        if result == ERROR_NO_MORE_ITEMS {
            break;
        }
        if result != ERROR_SUCCESS {
            continue;
        }
        let full_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let Some((family_name, version)) = parse_package_full_name(&full_name) else {
            continue;
        };
        let Some(install_root) = read_reg_string(root.0, &full_name, "PackageRootFolder") else {
            continue;
        };
        let install_dir = PathBuf::from(&install_root);
        let manifest_path = install_dir.join("AppxManifest.xml");
        let Ok(manifest_xml) = fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Some(parsed) = parse_appx_manifest(&manifest_xml) else {
            continue;
        };
        let executable_path = install_dir.join(parsed.executable.replace('/', "\\"));
        if !executable_path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            || !executable_path.is_file()
        {
            continue;
        }

        let alias_path = parsed.alias.and_then(|alias| {
            let alias_root = windows_apps_alias_root.as_ref()?;
            let family_alias = alias_root.join(&family_name).join(&alias);
            if is_app_exec_alias(&family_alias) {
                return Some(family_alias);
            }
            let flat_alias = alias_root.join(&alias);
            if is_app_exec_alias(&flat_alias) {
                return Some(flat_alias);
            }
            None
        });

        let aumid = alias_path
            .as_deref()
            .and_then(resolve_app_exec_alias)
            .map(|resolved| resolved.aumid)
            .filter(|id| !id.is_empty())
            .or_else(|| {
                parsed.app_id.and_then(|app_id| {
                    let candidate = format!("{family_name}!{app_id}");
                    validate_aumid(&candidate).ok().map(|()| candidate)
                })
            })
            .unwrap_or_default();

        let reg_display = read_reg_string(root.0, &full_name, "DisplayName")
            .filter(|name| is_usable_display_name(name));
        let display_name = parsed
            .display_name
            .filter(|name| is_usable_display_name(name))
            .or(reg_display)
            .unwrap_or_else(|| {
                family_name
                    .split('_')
                    .next()
                    .unwrap_or(&family_name)
                    .to_owned()
            });

        let launch_path = alias_path
            .as_ref()
            .unwrap_or(&executable_path)
            .to_string_lossy()
            .into_owned();
        let entry = InstalledUwpApp {
            display_name,
            package_family_name: family_name.clone(),
            package_full_name: full_name,
            aumid,
            install_location: install_root,
            executable_path: executable_path.to_string_lossy().into_owned(),
            alias_path: alias_path.map(|path| path.to_string_lossy().into_owned()),
            launch_path,
        };

        let replace = by_family
            .get(&family_name)
            .is_none_or(|(existing_ver, _)| version > *existing_ver);
        if replace {
            by_family.insert(family_name, (version, entry));
        }
    }

    let mut apps: Vec<InstalledUwpApp> = by_family.into_values().map(|(_, app)| app).collect();
    apps.sort_by(|a, b| {
        a.display_name
            .to_ascii_lowercase()
            .cmp(&b.display_name.to_ascii_lowercase())
            .then_with(|| a.package_family_name.cmp(&b.package_family_name))
    });
    apps
}

pub fn resolve_package(package_family_name: &str) -> Option<InstalledUwpApp> {
    let target = package_family_name.trim();
    if target.is_empty() {
        return None;
    }
    list_installed_packages()
        .into_iter()
        .find(|app| app.package_family_name.eq_ignore_ascii_case(target))
}

fn read_reg_string(parent: HKEY, subkey: &str, value_name: &str) -> Option<String> {
    let wide_subkey: Vec<u16> = subkey.encode_utf16().chain([0]).collect();
    let wide_value: Vec<u16> = value_name.encode_utf16().chain([0]).collect();
    let mut size = 0u32;
    let status = unsafe {
        RegGetValueW(
            parent,
            wide_subkey.as_ptr(),
            wide_value.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut size,
        )
    };
    if status != ERROR_SUCCESS || size < 2 {
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let status = unsafe {
        RegGetValueW(
            parent,
            wide_subkey.as_ptr(),
            wide_value.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

fn parse_package_full_name(full_name: &str) -> Option<(String, Vec<u64>)> {
    let parts: Vec<&str> = full_name.split('_').collect();
    if parts.len() < 5 {
        return None;
    }
    let name = parts[0];
    let version: Vec<u64> = parts[1]
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or(0))
        .collect();
    let publisher = *parts.last()?;
    let family = format!("{name}_{publisher}");
    validate_package(&family).ok()?;
    Some((family, version))
}

fn is_usable_display_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty() && !trimmed.starts_with("ms-resource:") && !trimmed.starts_with("@{")
}

#[derive(Debug, PartialEq, Eq)]
struct ManifestApp {
    app_id: Option<String>,
    executable: String,
    display_name: Option<String>,
    alias: Option<String>,
}

fn parse_appx_manifest(xml: &str) -> Option<ManifestApp> {
    let mut cursor = xml;
    let mut fallback: Option<ManifestApp> = None;

    while let Some(start) = cursor.find("<Application") {
        let after_tag = &cursor[start + "<Application".len()..];
        let Some(first_char) = after_tag.chars().next() else {
            break;
        };
        if !first_char.is_ascii_whitespace() && first_char != '>' {
            cursor = after_tag;
            continue;
        }
        let Some(open_end) = after_tag.find('>') else {
            break;
        };
        let open_attrs = &after_tag[..open_end];
        let body_and_rest = &after_tag[open_end + 1..];
        let (body, next_cursor) = if open_attrs.trim_end().ends_with('/') {
            ("", body_and_rest)
        } else if let Some(close_idx) = body_and_rest.find("</Application>") {
            (
                &body_and_rest[..close_idx],
                &body_and_rest[close_idx + "</Application>".len()..],
            )
        } else {
            (body_and_rest, "")
        };
        cursor = next_cursor;

        let Some(executable) = extract_xml_attr(open_attrs, "Executable") else {
            continue;
        };
        let app_id = extract_xml_attr(open_attrs, "Id");
        let hidden = extract_xml_attr(body, "AppListEntry")
            .is_some_and(|val| val.eq_ignore_ascii_case("none"));
        let display_name = extract_tag_attr(body, "VisualElements", "DisplayName");
        let alias = extract_tag_attr(body, "ExecutionAlias", "Alias");
        let candidate = ManifestApp {
            app_id,
            executable,
            display_name,
            alias,
        };
        if !hidden {
            return Some(candidate);
        }
        if fallback.is_none() {
            fallback = Some(candidate);
        }
    }
    fallback
}

fn extract_tag_attr(xml: &str, tag_suffix: &str, attr_name: &str) -> Option<String> {
    let mut search = xml;
    while let Some(pos) = search.find(tag_suffix) {
        let before = &search[..pos];
        let valid_start = before.ends_with('<') || before.ends_with(':');
        let after = &search[pos + tag_suffix.len()..];
        let valid_boundary = after
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_whitespace() || ch == '>' || ch == '/');
        if valid_start && valid_boundary {
            if let Some(tag_end) = after.find('>') {
                if let Some(value) = extract_xml_attr(&after[..tag_end], attr_name) {
                    return Some(value);
                }
            }
        }
        search = after;
    }
    None
}

fn extract_xml_attr(attrs: &str, name: &str) -> Option<String> {
    let mut search = attrs;
    while let Some(pos) = search.find(name) {
        let before_ok = pos == 0
            || search[..pos]
                .chars()
                .next_back()
                .is_some_and(|ch| ch.is_ascii_whitespace());
        let after = &search[pos + name.len()..];
        if before_ok {
            let trimmed = after.trim_start();
            if let Some(rest) = trimmed.strip_prefix('=') {
                let rest = rest.trim_start();
                let quote = rest.chars().next()?;
                if quote == '"' || quote == '\'' {
                    let rest = &rest[1..];
                    if let Some(end) = rest.find(quote) {
                        return Some(rest[..end].to_owned());
                    }
                }
            }
        }
        search = after;
    }
    None
}

pub fn fix_loopback(package: &str) -> io::Result<String> {
    validate_package(package)?;
    let mut system_dir = [0u16; 260];
    let length =
        unsafe { GetSystemDirectoryW(system_dir.as_mut_ptr(), system_dir.len() as u32) } as usize;
    if length == 0 || length >= system_dir.len() {
        return Err(io::Error::other("无法定位 Windows System32 目录。"));
    }
    let exe =
        PathBuf::from(OsString::from_wide(&system_dir[..length])).join("CheckNetIsolation.exe");
    let exe: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
    let verb: Vec<_> = "runas".encode_utf16().chain([0]).collect();
    let args: Vec<_> = format!("LoopbackExempt -a -n={package}")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: verb.as_ptr(),
        lpFile: exe.as_ptr(),
        lpParameters: args.as_ptr(),
        nShow: 0,
        ..Default::default()
    };
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_CANCELLED as i32) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "已取消 Windows 管理员授权。",
            ));
        }
        return Err(error);
    }
    if info.hProcess.is_null() {
        return Err(io::Error::other("无法确认 CheckNetIsolation 的执行状态。"));
    }
    let process = unsafe { OwnedHandle::from_raw_handle(info.hProcess) };
    if unsafe { WaitForSingleObject(process.as_raw_handle(), INFINITE) } != WAIT_OBJECT_0 {
        return Err(io::Error::last_os_error());
    }
    let mut code = 0;
    if unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut code) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if code != 0 {
        return Err(io::Error::other(format!(
            "CheckNetIsolation 执行失败（退出码 {code}）。"
        )));
    }
    Ok(format!("已为 {package} 添加回环豁免。"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_family_names_and_aumids() {
        assert!(validate_package("OpenAI.Codex_2p2nqsd0c76g0").is_ok());
        assert!(validate_aumid("OpenAI.Codex_2p2nqsd0c76g0!App").is_ok());
        for invalid in [
            "",
            "*",
            "OpenAI.Codex_2p2nqsd0c76g0 -c",
            "OpenAI.Codex_2p2nqsd0c76g0!App",
        ] {
            assert!(validate_package(invalid).is_err());
        }
        assert!(validate_aumid("OpenAI.Codex_2p2nqsd0c76g0").is_err());
        assert!(validate_aumid("OpenAI.Codex_2p2nqsd0c76g0!App bad").is_err());
    }

    #[test]
    fn parses_package_full_name_into_family_and_version() {
        let (family, version) =
            parse_package_full_name("OpenAI.Codex_26.1201.5006.0_x64__2p2nqsd0c76g0").unwrap();
        assert_eq!(family, "OpenAI.Codex_2p2nqsd0c76g0");
        assert_eq!(version, vec![26, 1201, 5006, 0]);
    }

    #[test]
    fn parses_codex_appx_manifest_primary_app_id_and_alias() {
        let xml = r#"
        <Applications>
          <Application Id="Hidden" Executable="app/hidden.exe">
            <uap:VisualElements DisplayName="Hidden" AppListEntry="none" />
          </Application>
          <Application Id="App" Executable="app/ChatGPT.exe" EntryPoint="Windows.FullTrustApplication">
            <uap:VisualElements DisplayName="ChatGPT" />
            <Extensions>
              <uap3:Extension Category="windows.appExecutionAlias">
                <uap3:AppExecutionAlias>
                  <desktop:ExecutionAlias Alias="chatgpt-desktop.exe" />
                </uap3:AppExecutionAlias>
              </uap3:Extension>
            </Extensions>
          </Application>
        </Applications>
        "#;
        let parsed = parse_appx_manifest(xml).unwrap();
        assert_eq!(parsed.app_id.as_deref(), Some("App"));
        assert_eq!(parsed.executable, "app/ChatGPT.exe");
        assert_eq!(parsed.display_name.as_deref(), Some("ChatGPT"));
        assert_eq!(parsed.alias.as_deref(), Some("chatgpt-desktop.exe"));
    }

    #[test]
    fn parses_app_exec_link_reparse_buffer_with_aumid() {
        let mut payload = Vec::new();
        payload.extend_from_slice(&3u32.to_le_bytes());
        for text in [
            "OpenAI.Codex_2p2nqsd0c76g0",
            "OpenAI.Codex_2p2nqsd0c76g0!App",
            r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1201.5006.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe",
            "0",
        ] {
            for unit in text.encode_utf16().chain([0]) {
                payload.extend_from_slice(&unit.to_le_bytes());
            }
        }
        let mut buffer = Vec::new();
        buffer.extend_from_slice(&IO_REPARSE_TAG_APPEXECLINK.to_le_bytes());
        buffer.extend_from_slice(&(payload.len() as u16).to_le_bytes());
        buffer.extend_from_slice(&0u16.to_le_bytes());
        buffer.extend_from_slice(&payload);

        let resolved = parse_app_exec_link_buffer(&buffer).unwrap();
        assert_eq!(resolved.package_family_name, "OpenAI.Codex_2p2nqsd0c76g0");
        assert_eq!(resolved.aumid, "OpenAI.Codex_2p2nqsd0c76g0!App");
        assert_eq!(
            resolved.executable_path,
            PathBuf::from(
                r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1201.5006.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe"
            )
        );
    }
}
