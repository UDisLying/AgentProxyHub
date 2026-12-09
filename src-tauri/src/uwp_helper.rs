use std::{
    ffi::OsString,
    io,
    mem::size_of,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::PathBuf,
};
use windows_sys::Win32::{
    Foundation::{ERROR_CANCELLED, WAIT_OBJECT_0},
    System::{
        SystemInformation::GetSystemDirectoryW,
        Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE},
    },
    UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
};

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
    fn accepts_family_names_only() {
        assert!(validate_package("OpenAI.Codex_2p2nqsd0c76g0").is_ok());
        for invalid in [
            "",
            "*",
            "OpenAI.Codex_2p2nqsd0c76g0 -c",
            "OpenAI.Codex_2p2nqsd0c76g0!App",
        ] {
            assert!(validate_package(invalid).is_err());
        }
    }
}
