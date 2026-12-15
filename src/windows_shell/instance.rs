//! One auto-reset event per interactive Windows session. The kernel creates it
//! atomically and holds a wake-up even before the first WebView exists.
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::OnceLock,
};
use windows::{
    core::{w, BOOL, HSTRING},
    Win32::{
        Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, SetEvent, WaitForSingleObject},
        UI::WindowsAndMessaging::*,
    },
};

static WAKE: OnceLock<OwnedHandle> = OnceLock::new();
static NAME: OnceLock<HSTRING> = OnceLock::new();

fn name() -> &'static HSTRING {
    NAME.get_or_init(|| {
        let mut key = String::from(r"Local\ReimuWP.30B45E11-56C9-49C9-A379-966EF63D212C");
        // Hidden QA runs must never raise or control a real listening session.
        if std::env::args().any(|a| a == "--test-window") {
            key.push_str(".Test");
        }
        #[cfg(test)]
        key.push_str(&format!(".Unit.{}", std::process::id()));
        HSTRING::from(key)
    })
}

pub fn register(hwnd: HWND) {
    unsafe {
        let _ = SetPropW(hwnd, name(), Some(HANDLE(hwnd.0)));
    }
}
pub fn unregister(hwnd: HWND) {
    unsafe {
        let _ = RemovePropW(hwnd, name());
    }
}

unsafe extern "system" fn grant_focus(hwnd: HWND, _: LPARAM) -> BOOL {
    unsafe {
        if GetPropW(hwnd, name()).0 == hwnd.0 {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != 0 {
                let _ = AllowSetForegroundWindow(pid);
                // The Explorer-launched process may have foreground rights only
                // for this user gesture. Activate immediately if already shown.
                if IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
                    let _ = SetForegroundWindow(hwnd);
                }
            }
            return BOOL(0);
        }
    }
    BOOL(1)
}

fn claim() -> windows::core::Result<bool> {
    unsafe {
        let handle = CreateEventW(None, false, false, name())?;
        let existing = GetLastError() == ERROR_ALREADY_EXISTS;
        let owner = OwnedHandle::from_raw_handle(handle.0);
        if existing {
            // Only grant activation to the marked Reimu HWND, never by title.
            let _ = EnumWindows(Some(grant_focus), LPARAM(0));
            SetEvent(handle)?;
            return Ok(false);
        }
        Ok(WAKE.set(owner).is_ok())
    }
}

pub fn start() -> bool {
    claim().unwrap_or_else(|_| {
        unsafe {
            let _ = MessageBoxW(
                None,
                w!("无法确认播放器是否已运行。请检查现有窗口或托盘图标后重试。"),
                w!("Reimu"),
                MB_OK | MB_ICONERROR,
            );
        }
        false
    })
}

pub fn requested() -> bool {
    WAKE.get().is_some_and(|handle| unsafe {
        WaitForSingleObject(HANDLE(handle.as_raw_handle()), 0) == WAIT_OBJECT_0
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_starts_have_one_owner_and_retain_an_early_wakeup() {
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    claim().unwrap()
                })
            })
            .collect();
        let owners = threads
            .into_iter()
            .map(|t| t.join().unwrap())
            .filter(|won| *won)
            .count();
        assert_eq!(owners, 1);
        assert!(requested());
        assert!(!requested());
        assert!(!claim().unwrap());
        assert!(requested());
    }
}
