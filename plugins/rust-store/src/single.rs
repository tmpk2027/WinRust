//! One Store window: a second launch shows the open one (restored, unhidden, back on a monitor,
//! foregrounded) instead of opening another or, when it is hung, exiting with nothing on screen.
//! Local copy of the shared logic: rust-store has no winrust-common dependency.

use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromWindow},
    System::Threading::CreateMutexW,
    UI::WindowsAndMessaging::*,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// True when an already-open Store window was shown and this launch should exit.
/// The mutex handle is deliberately leaked: it must live as long as the process.
pub fn show_existing() -> bool {
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, wide(r"Local\WinRust.Store").as_ptr());
        let starting = !h.is_null() && GetLastError() == ERROR_ALREADY_EXISTS;
        for _ in 0..40 {
            let old = FindWindowW(wide("RustStore").as_ptr(), std::ptr::null());
            if !old.is_null() {
                if IsHungAppWindow(old) != 0 {
                    return false; // hung: open our own instead of exiting silently
                }
                let mut pid = 0u32;
                GetWindowThreadProcessId(old, &mut pid);
                if pid != 0 {
                    AllowSetForegroundWindow(pid);
                }
                if IsIconic(old) != 0 {
                    ShowWindow(old, SW_RESTORE);
                } else if IsWindowVisible(old) == 0 {
                    ShowWindow(old, SW_SHOWNA);
                }
                if IsZoomed(old) == 0 && MonitorFromWindow(old, MONITOR_DEFAULTTONULL).is_null() {
                    SetWindowPos(old, std::ptr::null_mut(), 80, 80, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
                }
                BringWindowToTop(old);
                if SetForegroundWindow(old) == 0 {
                    SwitchToThisWindow(old, 1);
                }
                if GetForegroundWindow() != old {
                    let mut fi = FLASHWINFO { cbSize: size_of::<FLASHWINFO>() as u32, hwnd: old, dwFlags: FLASHW_ALL | FLASHW_TIMERNOFG, uCount: 2, dwTimeout: 0 };
                    FlashWindowEx(&mut fi);
                }
                return true;
            }
            if !starting {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(50)); // first instance still starting
        }
        false // mutex held but no window ever appeared: open our own
    }
}
