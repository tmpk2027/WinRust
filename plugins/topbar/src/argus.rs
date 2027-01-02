//! topbar: Argus's taskbar readings on the bar.
//!
//! Argus (the task manager) can put its hardware readings on the taskbar: a layered child window
//! ("ArgusTaskbarMonitor") of Explorer's taskbar, beside the notification area. Under the bar, Explorer's
//! taskbar is hidden — Argus finds it all the same, attaches to it, and the readings stay invisible with it.
//! The bar takes the monitor over: it becomes a child of the bar itself, and an invisible "TrayNotifyWnd"
//! stand-in over the bar's system group stands for the tray, so Argus puts the strip left of it just like it
//! would on the real taskbar. The layout reserves the strip's width the way it reserves the widgets' pills.
//! On the way out (the bar closes, a side bar takes over, Argus took its monitor away) the monitor goes back
//! under the taskbar it came from. Argus keeps full control of its strip: it measures, lays out, draws and
//! re-places it itself every half second; the bar only clears the room for it.
//!
//! Some versions keep measuring the original Shell_TrayWnd after SetParent. When it is our hidden host,
//! align its TrayNotifyWnd with the stand-in on the visible bar.

use super::*;

const MONITOR_CLASS: &str = "ArgusTaskbarMonitor";
const TRAY_CLASS: &str = "TrayNotifyWnd";

thread_local! {
    static ARGUS: Cell<isize> = const { Cell::new(0) }; // the monitor we host (0 = none)
    static HOME: Cell<isize> = const { Cell::new(0) }; // the taskbar it came from
    static TRAY: Cell<HWND> = const { Cell::new(null_mut()) }; // the tray stand-in Argus measures from
    static TRAY_KEY: Cell<(i32, i32, i32, i32)> = const { Cell::new((0, 0, 0, 0)) }; // the rect it was placed at
    static SLOT_W: Cell<i32> = const { Cell::new(0) }; // the strip's width, latched at its widest so far
    static LOOKS: Cell<u32> = const { Cell::new(0) }; // polls so far, for the absent cadence
    // (monitor, home, retry-at tick): a SetParent that failed (elevation, a lost race)
    // is not retried every second against the same pair; a new monitor/home pair is a
    // new generation and is tried at once
    static REFUSED: Cell<(isize, isize, u32)> = const { Cell::new((0, 0, 0)) };
}

/// Whether an absent strip is looked for on this poll: every fourth (4 s) is soon
/// enough to adopt one Argus just opened; a hosted strip is followed every poll.
fn look_due(look: u32, hosted: bool) -> bool {
    hosted || look.is_multiple_of(4)
}

/// Whether a refused adoption may be tried again: a different pair at once, the same
/// pair only after its backoff (30 polls), never in a 1 s retry loop.
fn adoption_due(refused: (isize, isize, u32), monitor: isize, home: isize, look: u32) -> bool {
    (refused.0, refused.1) != (monitor, home) || look >= refused.2
}

/// The class name of a window ("" when it has none).
unsafe fn class_of(w: HWND) -> String {
    let mut cls = [0u16; 64];
    let n = GetClassNameW(w, cls.as_mut_ptr(), 64).max(0) as usize;
    String::from_utf16_lossy(&cls[..n])
}

// FindWindowW only searches top-level windows. Argus creates a direct child of a taskbar.
unsafe fn strip_under(home: HWND) -> Option<(HWND, HWND)> {
    if home.is_null() || IsWindowVisible(home) != 0 { return None; }
    let child = FindWindowExW(home, null_mut(), wide(MONITOR_CLASS).as_ptr(), null());
    (!child.is_null()).then_some((child, home))
}

/// The apps edge moves when the strip reserves space. Measuring from it would feed that
/// movement back into Argus on each refresh. Only adjust the host Argus came from.
pub(super) fn tray_start(apps: i32, sys: i32) -> i32 {
    if ARGUS.get() != 0 && HOME.get() == HOST.get() as isize { sys } else { apps }
}

// An icon retry would make the strip's control window tear down a working monitor.
// Keep asking the same process's other windows for their missing icons.
pub(super) unsafe fn keep_control(recipient: HWND) -> bool {
    let m = ARGUS.get() as HWND;
    if m.is_null() { return false; }
    let pid = tray::window_pid(m);
    pid != 0 && pid == tray::window_pid(recipient) && class_of(recipient) == "ArgusTaskbarMonitorControl"
        && GetParent(m) == BAR.load(Relaxed) as HWND
}

/// Once a second (the status tick): take an Argus monitor that is invisible because its taskbar is, follow its
/// width, and let the stand-in track the layout. Everything is cheap window queries; Argus does the rest.
pub(crate) unsafe fn poll(hwnd: HWND) {
    let look = LOOKS.get().wrapping_add(1);
    LOOKS.set(look);
    // a side bar takes no strip (like the widgets): give one back if the bar was horizontal before
    if vert() || HOST.get().is_null() || CLOSING.load(Relaxed) {
        if ARGUS.get() != 0 {
            release(hwnd);
        }
        return;
    }
    let m = ARGUS.get() as HWND;
    if !m.is_null() {
        if GetParent(m) != hwnd || class_of(m) != MONITOR_CLASS {
            release(hwnd); // Argus closed its monitor, took it back, or moved it: the room goes free
        } else {
            follow(hwnd, m);
        }
        return;
    }
    if !look_due(look, false) {
        return; // no strip hosted: looking for one every second is idle cost
    }
    let Some((m, home)) = strip_under(HOST.get()).or_else(|| strip_under(find_other("Shell_TrayWnd"))) else { return };
    if GetParent(m) != home { return; }
    if !adoption_due(REFUSED.get(), m as isize, home as isize, look) {
        return;
    }
    if SetParent(m, hwnd).is_null() {
        REFUSED.set((m as isize, home as isize, look.wrapping_add(30)));
        return; // elevation or a lost race: leave it alone, retry after the backoff
    }
    REFUSED.set((0, 0, 0));
    HOME.set(home as isize);
    ARGUS.set(m as isize);
    make_tray(hwnd);
    sync_host();
    follow(hwnd, m);
}

/// The invisible tray stand-in over the bar's system group: the rect Argus reads the notification area from.
unsafe fn make_tray(hwnd: HWND) {
    if !TRAY.get().is_null() {
        return;
    }
    let cls = wide(TRAY_CLASS);
    let hi = GetModuleHandleW(null());
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), hInstance: hi, lpszClassName: cls.as_ptr(), ..zeroed() });
    // never visible: an invisible child takes no input and draws nothing, and its rect is all Argus needs
    TRAY.set(CreateWindowExW(0, cls.as_ptr(), null(), WS_CHILD, 0, 0, 1, 1, hwnd, null_mut(), hi, null()));
    TRAY_KEY.set((0, 0, 0, 0));
}

/// Puts the stand-in over the system group, where the layout says it is now. Called on every paint of the
/// right group and after an adoption, so Argus always measures the tray where it is.
pub(crate) unsafe fn place_tray(sys0: i32, sys1: i32, top: i32, bot: i32) {
    let t = TRAY.get();
    if t.is_null() || sys1 <= sys0 {
        return;
    }
    let key = (sys0, top, sys1, bot);
    if TRAY_KEY.get() == key {
        return;
    }
    TRAY_KEY.set(key);
    SetWindowPos(t, null_mut(), sys0, top, sys1 - sys0, bot - top, SWP_NOZORDER | SWP_NOACTIVATE);
}

/// The width the strip takes on the bar (0 without one, or on a side bar). Latched at its widest so far, the
/// way the widgets' pills keep their size: a reading that gains a digit must not move the row on the bar.
pub(crate) fn width() -> i32 {
    if vert() || ARGUS.get() == 0 || second::lent() { // the one readings strip stands on the main bar
        return 0;
    }
    SLOT_W.get() + sc(6)
}

/// The strip's width, as it is now (never smaller than what it has already taken this run).
unsafe fn follow(hwnd: HWND, m: HWND) {
    let mut r: RECT = zeroed();
    if GetWindowRect(m, &mut r) != 0 && r.right > r.left && r.right - r.left > SLOT_W.get() {
        SLOT_W.set(r.right - r.left);
        InvalidateRect(hwnd, null(), 0);
    }
}

/// Give the monitor back before removing either the tray stand-in or its original host.
pub(crate) unsafe fn release(hwnd: HWND) {
    let m = ARGUS.replace(0) as HWND;
    if m.is_null() { return; }
    let home = HOME.replace(0) as HWND;
    SLOT_W.set(0);
    // Argus may already have reattached to a new taskbar. Leave its new parent alone.
    if GetParent(m) == hwnd && class_of(m) == MONITOR_CLASS && class_of(home) == "Shell_TrayWnd" {
        SetParent(m, home);
    }
    let t = TRAY.get();
    if !t.is_null() {
        DestroyWindow(t);
        TRAY.set(null_mut());
        TRAY_KEY.set((0, 0, 0, 0));
    }
    if !hwnd.is_null() {
        InvalidateRect(hwnd, null(), 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_absent_strip_is_looked_for_at_a_cadence_and_a_refusal_backs_off() {
        assert!((1..=8).filter(|&n| look_due(n, false)).count() == 2, "absent: one look in four");
        assert!((1..=8).all(|n| look_due(n, true)), "hosted: followed every poll");
        assert!(adoption_due((0, 0, 0), 10, 20, 1), "never refused: try at once");
        assert!(!adoption_due((10, 20, 31), 10, 20, 30), "the same pair waits out its backoff");
        assert!(adoption_due((10, 20, 31), 10, 20, 31), "then it is tried again, with a cap");
        assert!(adoption_due((10, 20, 31), 11, 20, 2), "a new monitor is a new generation: at once");
        assert!(adoption_due((10, 20, 31), 10, 21, 2), "a new home likewise");
    }

    #[test]
    fn finds_a_child_strip_and_keeps_the_tray_anchor_stable_as_it_grows() {
        unsafe {
            // A private message-only window and its child. No real taskbar is involved.
            let hi = GetModuleHandleW(null());
            let class = wide(MONITOR_CLASS);
            let wc = WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), hInstance: hi, lpszClassName: class.as_ptr(), ..zeroed() };
            assert_ne!(RegisterClassW(&wc), 0);
            let home = CreateWindowExW(0, wide("STATIC").as_ptr(), null(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), hi, null());
            assert!(!home.is_null());
            assert_eq!(strip_under(home), None);
            let m = CreateWindowExW(0, class.as_ptr(), null(), WS_CHILD, 0, 0, 100, 20, home, null_mut(), hi, null());
            assert!(!m.is_null());
            assert_eq!(strip_under(home), Some((m, home)));
            HOST.set(home);
            HOME.set(home as isize);
            ARGUS.set(m as isize);
            for (size, reserved) in [(100, 100), (130, 130), (90, 130)] {
                SetWindowPos(m, null_mut(), 0, 0, size, 20, SWP_NOZORDER | SWP_NOACTIVATE);
                follow(home, m);
                assert_eq!(SLOT_W.get(), reserved);
                assert_eq!(tray_start(500 - reserved, 600), 600);
            }
            release(home);
            assert_eq!(SLOT_W.get(), 0);
            assert_eq!(tray_start(500, 600), 500);
            HOST.set(null_mut());
            DestroyWindow(home);
            UnregisterClassW(class.as_ptr(), hi);
        }
    }
}
