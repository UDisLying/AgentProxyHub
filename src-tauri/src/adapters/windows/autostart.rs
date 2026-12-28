use std::{
    env, io,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
        RRF_RT_REG_SZ,
    },
};

pub const MINIMIZED_ARG: &str = "--minimized";
const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "AgentProxyHub";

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

pub fn build_run_command(exe: &Path) -> String {
    format!("\"{}\" {MINIMIZED_ARG}", exe.display())
}

pub fn is_enabled() -> bool {
    let subkey: Vec<u16> = RUN_SUBKEY.encode_utf16().chain([0]).collect();
    let value: Vec<u16> = VALUE_NAME.encode_utf16().chain([0]).collect();
    let mut size = 0u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut size,
        )
    };
    status == ERROR_SUCCESS && size > 2
}

pub fn sync_path_if_enabled() {
    if is_enabled() {
        let _ = set_enabled(true);
    }
}

pub fn set_enabled(enabled: bool) -> io::Result<()> {
    let subkey: Vec<u16> = RUN_SUBKEY.encode_utf16().chain([0]).collect();
    let value_name: Vec<u16> = VALUE_NAME.encode_utf16().chain([0]).collect();

    if enabled {
        let exe = env::current_exe()?;
        let command = build_run_command(&exe);
        let wide_cmd: Vec<u16> = command.encode_utf16().chain([0]).collect();
        let mut handle: HKEY = null_mut();
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                null_mut(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE | KEY_READ,
                null(),
                &mut handle,
                null_mut(),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let key = RegKey(handle);
        let byte_len = (wide_cmd.len() * std::mem::size_of::<u16>()) as u32;
        let write_status = unsafe {
            RegSetValueExW(
                key.0,
                value_name.as_ptr(),
                0,
                REG_SZ,
                wide_cmd.as_ptr().cast(),
                byte_len,
            )
        };
        if write_status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(write_status as i32));
        }
        Ok(())
    } else {
        let mut handle: HKEY = null_mut();
        let open_status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut handle,
            )
        };
        if open_status == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        if open_status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(open_status as i32));
        }
        let key = RegKey(handle);
        let del_status = unsafe { RegDeleteValueW(key.0, value_name.as_ptr()) };
        if del_status == ERROR_SUCCESS || del_status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(del_status as i32))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_quoted_minimized_command_line() {
        let cmd = build_run_command(Path::new(
            r"C:\Program Files\AgentProxyHub\agent-proxy-hub.exe",
        ));
        assert_eq!(
            cmd,
            r#""C:\Program Files\AgentProxyHub\agent-proxy-hub.exe" --minimized"#
        );
    }
}
