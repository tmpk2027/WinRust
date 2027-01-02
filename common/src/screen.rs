//! Whether anyone can see the screen: the display is on and the session is not locked.
//! Decorative polling (lyrics, wallpaper covering checks, backdrop frames, status reads)
//! gates on `awake()` instead of waking the CPU/GPU for a picture nobody sees. A program
//! calls `listen(hwnd)` once and forwards its window messages to `message()`; until then
//! `awake()` is true, so a program that never listens behaves as before.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{
        Power::{POWERBROADCAST_SETTING, RegisterPowerSettingNotification},
        RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification},
        SystemServices::GUID_CONSOLE_DISPLAY_STATE,
    },
    UI::WindowsAndMessaging::{
        DEVICE_NOTIFY_WINDOW_HANDLE, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMECRITICAL, PBT_APMRESUMESTANDBY,
        PBT_APMRESUMESUSPEND, PBT_APMSUSPEND, PBT_POWERSETTINGCHANGE, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE,
        WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
    },
};

static DISPLAY_ON: AtomicBool = AtomicBool::new(true);
static LOCKED: AtomicBool = AtomicBool::new(false);

/// The display is on, as far as Windows told us (dimmed still counts as on).
pub fn display_on() -> bool {
    DISPLAY_ON.load(Relaxed)
}

/// The session is locked (the lock screen is up): the desktop is not what is shown.
pub fn locked() -> bool {
    LOCKED.load(Relaxed)
}

/// Someone can see the desktop: display on and session unlocked.
pub fn awake() -> bool {
    awake_of(display_on(), locked())
}

fn awake_of(display_on: bool, locked: bool) -> bool {
    display_on && !locked
}

/// How often a poll of `base_ms` should run: at its pace while awake and visible, at a
/// slow heartbeat while the screen is dark/locked or the surface is hidden, so coming
/// back is noticed within `slow_ms` without a busy loop meanwhile.
pub fn poll_ms(base_ms: u32, awake: bool, visible: bool) -> u32 {
    if awake && visible { base_ms } else { base_ms.max(1_000) }
}

/// Ask Windows to tell `hwnd` about display and session changes. The window lives as
/// long as the program; there is nothing to unregister on the way out.
///
/// # Safety
/// `hwnd` must be a live window of this process.
pub unsafe fn listen(hwnd: HWND) {
    unsafe {
        WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        RegisterPowerSettingNotification(hwnd as _, &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
    }
}

/// One window message: true when it was a display/session change and was taken.
/// `wp`/`lp` are the message's wParam/lParam as plain integers, so any message loop
/// (windows-sys or windows crate) can forward without converting types.
///
/// # Safety
/// For `WM_POWERBROADCAST`/`PBT_POWERSETTINGCHANGE`, `lp` must be the message's own
/// lParam (a live `POWERBROADCAST_SETTING`), as delivered by Windows.
pub unsafe fn message(msg: u32, wp: usize, lp: isize) -> bool {
    match msg {
        WM_WTSSESSION_CHANGE => match wp as u32 {
            WTS_SESSION_LOCK => {
                LOCKED.store(true, Relaxed);
                true
            }
            WTS_SESSION_UNLOCK => {
                LOCKED.store(false, Relaxed);
                DISPLAY_ON.store(true, Relaxed);
                true
            }
            _ => false,
        },
        WM_POWERBROADCAST => match wp as u32 {
            PBT_APMSUSPEND => {
                DISPLAY_ON.store(false, Relaxed);
                true
            }
            PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND | PBT_APMRESUMECRITICAL | PBT_APMRESUMESTANDBY => {
                DISPLAY_ON.store(true, Relaxed);
                true
            }
            PBT_POWERSETTINGCHANGE if lp != 0 => {
                let s = unsafe { &*(lp as *const POWERBROADCAST_SETTING) };
                let g = GUID_CONSOLE_DISPLAY_STATE;
                if (s.PowerSetting.data1, s.PowerSetting.data2, s.PowerSetting.data3, s.PowerSetting.data4)
                    != (g.data1, g.data2, g.data3, g.data4)
                    || s.DataLength == 0
                {
                    return false;
                }
                match s.Data[0] {
                    0 => DISPLAY_ON.store(false, Relaxed),
                    1 => DISPLAY_ON.store(true, Relaxed),
                    _ => {} // dimmed: still on
                }
                true
            }
            _ => false,
        },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{awake_of, poll_ms};

    #[test]
    fn awake_needs_the_display_on_and_the_session_unlocked() {
        assert!(awake_of(true, false));
        assert!(!awake_of(false, false), "display off");
        assert!(!awake_of(true, true), "locked");
        assert!(!awake_of(false, true));
    }

    #[test]
    fn a_dark_or_hidden_poll_slows_to_a_heartbeat() {
        assert_eq!(poll_ms(100, true, true), 100);
        assert_eq!(poll_ms(100, false, true), 1_000);
        assert_eq!(poll_ms(250, true, false), 1_000);
        assert_eq!(poll_ms(4_000, false, false), 4_000, "already slow: unchanged");
    }
}
