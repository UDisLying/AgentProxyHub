use std::{
    io,
    os::windows::io::{FromRawHandle, OwnedHandle},
    ptr::null,
};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
    System::Threading::CreateMutexW,
    UI::WindowsAndMessaging::{
        MessageBoxW, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_TOPMOST,
    },
};

const MUTEX_NAME: &str = r"Local\AgentProxyHub.SingleInstance";

pub struct SingleInstanceGuard {
    _mutex: OwnedHandle,
}

impl SingleInstanceGuard {
    /// Acquire the named Windows mutex for the default application instance.
    /// Returns `Ok(None)` when another instance is already running.
    pub fn acquire() -> io::Result<Option<Self>> {
        Self::acquire_named(MUTEX_NAME)
    }

    fn acquire_named(name: &str) -> io::Result<Option<Self>> {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let handle = unsafe { CreateMutexW(null(), 0, wide.as_ptr()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let mutex = unsafe { OwnedHandle::from_raw_handle(handle) };
        if already_exists {
            return Ok(None);
        }
        Ok(Some(Self { _mutex: mutex }))
    }
}

pub fn notify_already_running() {
    let title: Vec<u16> = "AgentProxyHub 已在运行".encode_utf16().chain([0]).collect();
    let text: Vec<u16> =
        "检测到 AgentProxyHub 已在后台运行，不允许重复启动多个实例。\n请点击系统托盘中的 AgentProxyHub 图标打开主窗口。"
            .encode_utf16()
            .chain([0])
            .collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_acquisition_of_same_mutex_returns_none() {
        let name = format!(r"Local\AgentProxyHub.TestSingleInstance.{}", std::process::id());
        let first = SingleInstanceGuard::acquire_named(&name).unwrap();
        assert!(first.is_some());
        let second = SingleInstanceGuard::acquire_named(&name).unwrap();
        assert!(second.is_none());
        drop(first);
        let third = SingleInstanceGuard::acquire_named(&name).unwrap();
        assert!(third.is_some());
    }
}
