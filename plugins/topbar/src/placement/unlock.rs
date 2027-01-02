//! topbar: the work area after the session is unlocked.

use super::*;
use std::sync::atomic::{AtomicBool, AtomicU64};
use windows_sys::Win32::System::Power::{POWERBROADCAST_SETTING, RegisterPowerSettingNotification};
use windows_sys::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows_sys::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;

pub(crate) const UNLOCK_TIMER: usize = 50; // looks at the work area again after an unlock

/// Waits between the looks after an unlock, in ms: 1.5, 4, 9 and 19 seconds after it.
const LOOKS: [u32; 4] = [1500, 2500, 5000, 10_000];

thread_local! {
    static LOOK: Cell<usize> = const { Cell::new(0) }; // the look UNLOCK_TIMER waits for
}

static DISPLAY_ON: AtomicBool = AtomicBool::new(true);
static LOCKED: AtomicBool = AtomicBool::new(false);
static SETTLE_UNTIL: AtomicU64 = AtomicU64::new(0);

/// Whether the display is on (as far as Windows told us). Decorative animation stops while it
/// is off: repainting a layered bar and island nobody can see only keeps the GPU and the UI
/// thread busy, and the pointer pays for it the moment the display comes back.
pub(crate) fn display_on() -> bool {
    DISPLAY_ON.load(Relaxed)
}

/// Someone can see the bar: the display is on and the session is not locked. Polling
/// that only feeds what is shown (status reads, wifi, notifications, widgets) gates on
/// this, not on the display alone: a locked session with the display on showed the
/// lock screen while the bar kept sampling behind it.
pub(crate) fn awake() -> bool {
    display_on() && !LOCKED.load(Relaxed)
}

/// The first moments after the display comes back, the session unlocks or the machine resumes:
/// the driver, DWM and every app repaint at once. Decorative work (the flowing rim, the island
/// equalizer) waits this out so the pointer moves first; real input and alerts never wait.
pub(crate) fn settling() -> bool {
    (unsafe { now_ms() }) < SETTLE_UNTIL.load(Relaxed)
}

pub(crate) fn wake_settle() {
    DISPLAY_ON.store(true, Relaxed);
    SETTLE_UNTIL.store(unsafe { now_ms() } + 2500, Relaxed);
}

/// Windows sends WM_WTSSESSION_CHANGE only to windows that asked for it, and the console
/// display state only to windows that registered for it. The bar lives as long as its process.
pub(crate) unsafe fn listen_unlock(hwnd: HWND) {
    WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
    RegisterPowerSettingNotification(hwnd as _, &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
}

/// WM_POWERBROADCAST: display off/on, suspend and resume. Returns true when it was one of ours.
pub(crate) unsafe fn power_broadcast(hwnd: HWND, wp: usize, lp: isize) -> bool {
    match wp as u32 {
        PBT_APMSUSPEND => {
            DISPLAY_ON.store(false, Relaxed);
            true
        }
        PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND | PBT_APMRESUMECRITICAL | PBT_APMRESUMESTANDBY => {
            wake_settle();
            reset_drift_gate();
            LOOK.set(0);
            SetTimer(hwnd, UNLOCK_TIMER, LOOKS[0], None);
            true
        }
        PBT_POWERSETTINGCHANGE if lp != 0 => {
            let s = &*(lp as *const POWERBROADCAST_SETTING);
            let g = GUID_CONSOLE_DISPLAY_STATE;
            if (s.PowerSetting.data1, s.PowerSetting.data2, s.PowerSetting.data3, s.PowerSetting.data4) != (g.data1, g.data2, g.data3, g.data4) || s.DataLength == 0 {
                return false;
            }
            match s.Data[0] {
                0 => DISPLAY_ON.store(false, Relaxed), // off
                1 => wake_settle(),                     // on
                _ => {}                                  // dimmed: still on, nothing to do
            }
            true
        }
        _ => false,
    }
}

/// On unlock Windows takes the bar's strip back several times within a second (#2014). That used up the corrections of
/// `drift_gate`, and maximized windows stayed under the bar until its minute was over. A few later looks put the strip
/// back once things are quiet: one correction each, so a real fight with Explorer (#312) still ends.
pub(crate) unsafe fn session_changed(hwnd: HWND, event: u32) {
    if event == WTS_SESSION_LOCK {
        LOCKED.store(true, Relaxed);
    }
    if event == WTS_SESSION_UNLOCK {
        LOCKED.store(false, Relaxed);
        wake_settle();
        reset_drift_gate();
        LOOK.set(0);
        SetTimer(hwnd, UNLOCK_TIMER, LOOKS[0], None);
    }
}

pub(crate) unsafe fn unlock_look(hwnd: HWND) {
    let next = LOOK.get() + 1;
    LOOK.set(next);
    match LOOKS.get(next) {
        Some(&ms) => _ = SetTimer(hwnd, UNLOCK_TIMER, ms, None),
        None => _ = KillTimer(hwnd, UNLOCK_TIMER),
    }
    if work_area_drifted() {
        fix_work_area_drift(hwnd);
    }
    InvalidateRect(hwnd, null(), 0); // the settle is over by the later looks: decorative work resumes
}

#[cfg(test)]
#[test]
fn looks_after_an_unlock_come_soon_and_end_before_the_drift_gate_opens() {
    // the strip is lost four times in the first second: the gate lets three corrections through and closes
    let mut g = (0, 0);
    let ok: Vec<bool> = [100, 400, 700, 900].map(|t| { let (n, ok) = drift_gate(g, t); g = n; ok }).to_vec();
    assert_eq!(ok, [true, true, true, false]);
    assert!(LOOKS[0] <= 2000, "windows stay under the bar until the first look");
    assert!(LOOKS.is_sorted(), "a lasting fight gets fewer and fewer corrections");
    assert!(LOOKS.iter().sum::<u32>() < 60_000);
}
