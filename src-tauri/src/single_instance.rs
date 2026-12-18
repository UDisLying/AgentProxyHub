use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ALREADY_EXISTS, WAIT_OBJECT_0},
    System::Threading::{
        CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
        INFINITE,
    },
    UI::WindowsAndMessaging::{
        MessageBoxW, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_TOPMOST,
    },
};

const MUTEX_NAME: &str = r"Local\AgentProxyHub.SingleInstance";
const ACTIVATE_EVENT_NAME: &str = r"Local\AgentProxyHub.ActivateWindow";

pub struct SingleInstanceGuard {
    _mutex: OwnedHandle,
    activate_event: Option<Arc<OwnedHandle>>,
}

/// Managed wrapper that keeps the single-instance mutex alive for normal execution
/// while allowing the in-app updater to release it cleanly right before launching NSIS.
pub struct SingleInstanceHolder(Mutex<Option<SingleInstanceGuard>>);

impl SingleInstanceHolder {
    pub fn new(guard: SingleInstanceGuard) -> Self {
        Self(Mutex::new(Some(guard)))
    }

    pub fn release(&self) {
        if let Ok(mut slot) = self.0.lock() {
            let _ = slot.take();
        }
    }
}

impl SingleInstanceGuard {
    /// Acquire the named Windows mutex for the default application instance, retrying briefly
    /// to tolerate old-process teardown right after an in-app NSIS update relaunch.
    /// Returns `Ok(None)` when another instance is still running.
    pub fn acquire() -> io::Result<Option<Self>> {
        Self::acquire_named_with_retry(MUTEX_NAME, ACTIVATE_EVENT_NAME, Duration::from_millis(600))
    }

    fn acquire_named_with_retry(
        mutex_name: &str,
        event_name: &str,
        max_wait: Duration,
    ) -> io::Result<Option<Self>> {
        let deadline = Instant::now() + max_wait;
        loop {
            if let Some(guard) = Self::acquire_named(mutex_name, event_name)? {
                return Ok(Some(guard));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn acquire_named(mutex_name: &str, event_name: &str) -> io::Result<Option<Self>> {
        let wide_mutex: Vec<u16> = mutex_name.encode_utf16().chain([0]).collect();
        let handle = unsafe { CreateMutexW(null(), 0, wide_mutex.as_ptr()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let mutex = unsafe { OwnedHandle::from_raw_handle(handle) };
        if already_exists {
            return Ok(None);
        }

        let wide_event: Vec<u16> = event_name.encode_utf16().chain([0]).collect();
        let event = unsafe { CreateEventW(null(), 0, 0, wide_event.as_ptr()) };
        let activate_event = if event.is_null() {
            None
        } else {
            Some(Arc::new(unsafe { OwnedHandle::from_raw_handle(event) }))
        };

        Ok(Some(Self {
            _mutex: mutex,
            activate_event,
        }))
    }

    pub fn spawn_activation_listener<F>(&self, on_activate: F)
    where
        F: Fn() + Send + 'static,
    {
        let Some(event) = self.activate_event.clone() else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("single-instance-wakeup".into())
            .spawn(move || loop {
                let wait = unsafe { WaitForSingleObject(event.as_raw_handle(), INFINITE) };
                if wait == WAIT_OBJECT_0 {
                    on_activate();
                } else {
                    break;
                }
            });
    }
}

/// Signals the running primary instance to bring its main window to the foreground.
/// Falls back to a warning message box only if signaling the event fails.
pub fn notify_or_activate_existing() {
    if !signal_named_event(ACTIVATE_EVENT_NAME) {
        notify_already_running();
    }
}

fn signal_named_event(event_name: &str) -> bool {
    let wide: Vec<u16> = event_name.encode_utf16().chain([0]).collect();
    let handle = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, wide.as_ptr()) };
    if handle.is_null() {
        return false;
    }
    let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
    unsafe { SetEvent(handle.as_raw_handle()) != 0 }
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
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn second_acquisition_returns_none_and_signals_wakeup_listener() {
        let pid = std::process::id();
        let mutex = format!(r"Local\AgentProxyHub.TestSingleInstance.{pid}");
        let event = format!(r"Local\AgentProxyHub.TestActivate.{pid}");

        let first = SingleInstanceGuard::acquire_named(&mutex, &event)
            .unwrap()
            .expect("first instance acquires guard");
        let (tx, rx) = mpsc::channel();
        first.spawn_activation_listener(move || {
            let _ = tx.send(());
        });

        let second = SingleInstanceGuard::acquire_named(&mutex, &event).unwrap();
        assert!(second.is_none());
        assert!(signal_named_event(&event));
        rx.recv_timeout(Duration::from_secs(2))
            .expect("primary instance received activation signal");

        drop(first);
        let third = SingleInstanceGuard::acquire_named(&mutex, &event).unwrap();
        assert!(third.is_some());
    }

    #[test]
    fn retry_acquires_mutex_released_during_update_handoff() {
        let pid = std::process::id();
        let mutex = format!(r"Local\AgentProxyHub.TestRetrySingleInstance.{pid}");
        let event = format!(r"Local\AgentProxyHub.TestRetryActivate.{pid}");

        let first = SingleInstanceGuard::acquire_named(&mutex, &event)
            .unwrap()
            .expect("first instance acquires guard");
        let holder = Arc::new(SingleInstanceHolder::new(first));
        let releaser = holder.clone();
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            releaser.release();
        });

        let acquired =
            SingleInstanceGuard::acquire_named_with_retry(&mutex, &event, Duration::from_secs(2))
                .unwrap();
        handle.join().unwrap();
        assert!(acquired.is_some());
    }
}
