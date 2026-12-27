//! Hot corners: the pointer resting in a screen corner runs an action (show the desktop, Task View, lock,
//! a screenshot, Start, quick settings), one choice per corner, the same on every monitor. Off by default:
//! every corner starts as "nothing", and a corner only acts after the pointer has stayed in it for the
//! dwell time, so passing through a corner on the way somewhere else does nothing. It registers no hotkey
//! and simulates no keys of its own: the actions call the bar's own code directly (Task View mirrors the
//! bar's Task View button, including its Win+Tab to Explorer when Explorer's taskbar is there).

use super::*;

/// The bar timer that polls the pointer while any corner is on. 52 is free on the bar window (bar_timer
/// uses 1-9, 41-46 and 51; the named ones are 10, 47-50, 60, 61 and 88).
pub(crate) const TIMER: usize = 52;
const POLL_MS: u32 = 50;
/// How close to both edges of a monitor the pointer must be, in physical pixels (the process is
/// per-monitor aware): a small square in the very corner, easy to hit by pushing the pointer into it.
const ZONE: i32 = 6;

/// What a corner does. Stored per corner as its number (0 = the default: nothing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum Action {
    Off = 0,
    Desktop = 1,   // show the desktop, and bring the windows back on the next rest
    TaskView = 2,  // Task View, or our Alt+Tab grid without Explorer
    Lock = 3,      // lock the workstation
    Snip = 4,      // pick a region to capture (the Win+Shift+S overlay)
    Start = 5,     // the Start panel
    Quick = 6,     // the quick settings panel
}

impl Action {
    pub(crate) fn from_opt(v: u32) -> Action {
        match v {
            1 => Action::Desktop,
            2 => Action::TaskView,
            3 => Action::Lock,
            4 => Action::Snip,
            5 => Action::Start,
            6 => Action::Quick,
            _ => Action::Off, // 0, and anything a hand-edited file may hold
        }
    }
}

/// The four corners in settings order: top-left, top-right, bottom-left, bottom-right.
pub(crate) const CORNERS: [Opt; 4] = [Opt::HotCornerTL, Opt::HotCornerTR, Opt::HotCornerBL, Opt::HotCornerBR];

fn action_of(corner: usize) -> Action {
    CORNERS.get(corner).map_or(Action::Off, |&o| Action::from_opt(opt(o)))
}

pub(crate) fn enabled() -> bool {
    (0..4).any(|c| action_of(c) != Action::Off)
}

/// How long the pointer must rest in a corner before it acts, by the HotCornerDelay choice:
/// 0 normal (the default), 1 short, 2 long, 3 longest.
pub(crate) fn delay_ms(choice: u32) -> u64 {
    [350, 150, 650, 1100][choice.min(3) as usize]
}

/// Which corner of which monitor the point is in: (monitor index, corner 0-3 as in CORNERS).
/// Monitors are [left, top, right, bottom] in the same physical pixels as the point. A corner shared
/// by two monitors belongs to the monitor the point is actually on; the dwell keeps a pass-through quiet.
pub(crate) fn corner_at(x: i32, y: i32, monitors: &[[i32; 4]], zone: i32) -> Option<(usize, usize)> {
    monitors.iter().enumerate().find_map(|(i, m)| {
        let (left, right) = (x < m[0] + zone, x >= m[2] - zone);
        let (top, bottom) = (y < m[1] + zone, y >= m[3] - zone);
        let inside = x >= m[0] && x < m[2] && y >= m[1] && y < m[3];
        match (inside, top, bottom, left, right) {
            (true, true, _, true, _) => Some((i, 0)),
            (true, true, _, _, true) => Some((i, 1)),
            (true, _, true, true, _) => Some((i, 2)),
            (true, _, true, _, true) => Some((i, 3)),
            _ => None,
        }
    })
}

/// The dwell: a corner fires once, after the pointer has rested in it for the whole delay, and not
/// again until the pointer has left it (or the corner's action was changed under it). Pure, so the
/// timing rules are tested without Windows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Dwell {
    key: Option<(usize, usize, u32)>, // (monitor, corner, action number)
    since: u64,
    fired: bool,
}

impl Dwell {
    pub(crate) const fn new() -> Dwell {
        Dwell { key: None, since: 0, fired: false }
    }

    /// One look at the pointer. `key` is the corner it rests in now (None: in no live corner).
    /// True exactly once per rest: when the delay has passed.
    pub(crate) fn step(&mut self, key: Option<(usize, usize, u32)>, now: u64, delay: u64) -> bool {
        if key != self.key {
            *self = Dwell { key, since: now, fired: false };
            return false;
        }
        if key.is_some() && !self.fired && now.saturating_sub(self.since) >= delay {
            self.fired = true;
            return true;
        }
        false
    }
}

thread_local! {
    static RUNNING: Cell<bool> = const { Cell::new(false) }; // the poll timer is set on the bar
    static DWELL: Cell<Dwell> = const { Cell::new(Dwell::new()) };
}

/// Starts or stops the pointer poll to match the settings. Called at startup, on the bar's one-second
/// tick (so a change made in rust-settings, which reloads the options, takes effect by itself) and
/// straight from the settings rows. Cheap when nothing changed: the timer is only touched on a flip.
pub(crate) unsafe fn sync(hwnd: HWND) {
    if hwnd.is_null() {
        return;
    }
    let want = enabled();
    if RUNNING.replace(want) == want {
        return;
    }
    DWELL.set(Dwell::new());
    if want {
        SetTimer(hwnd, TIMER, POLL_MS, None);
    } else {
        KillTimer(hwnd, TIMER);
    }
}

/// `sync` on the main bar, for the settings rows (they run on the bar's thread).
pub(crate) fn sync_bar() {
    unsafe { sync(BAR.load(Relaxed) as HWND) }
}

/// Every monitor's rectangle, physical pixels. Asked on each poll while a corner is on (20 times a
/// second): a display plugged in or rearranged is picked up at once, with no cache to go stale.
unsafe fn monitors() -> Vec<[i32; 4]> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> i32 {
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(m, &mut mi) != 0 {
            let r = mi.rcMonitor;
            (*(lp as *mut Vec<[i32; 4]>)).push([r.left, r.top, r.right, r.bottom]);
        }
        1
    }
    let mut v = Vec::new();
    EnumDisplayMonitors(null_mut(), null(), Some(each), &mut v as *mut _ as LPARAM);
    v
}

/// One poll: where the pointer is, whether it has rested in a live corner long enough, and the action.
/// Never while a full-screen app owns the screen (its corners are its own, as with the dock's corner),
/// while a screenshot region is being picked, or while a mouse button or a modifier is held (a drag
/// ending in a corner, an Alt+Tab in progress: neither is a rest).
pub(crate) unsafe fn tick(hwnd: HWND) {
    if !enabled() {
        sync(hwnd); // the last corner was switched off under us
        return;
    }
    let held = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
        .iter()
        .any(|&k| GetAsyncKeyState(k as i32) < 0);
    if held || FULLSCREEN.load(Relaxed) || fullscreen_now(hwnd) || clip::running() {
        DWELL.set(Dwell::new());
        return;
    }
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    let key = corner_at(pt.x, pt.y, &monitors(), ZONE).and_then(|(mon, corner)| {
        let action = action_of(corner);
        (action != Action::Off).then_some((mon, corner, action as u32))
    });
    let mut dwell = DWELL.get();
    let fire = dwell.step(key, now_ms(), delay_ms(opt(Opt::HotCornerDelay)));
    DWELL.set(dwell);
    if fire && let Some((_, _, action)) = key {
        run(hwnd, Action::from_opt(action));
    }
}

/// The action itself, through the same code the bar's buttons use: no hotkey is registered and no
/// combination is faked, except Task View with Explorer up, which sends Win+Tab exactly as the bar's
/// Task View button does in that state (Explorer owns Task View then; our own hook passes it through).
unsafe fn run(hwnd: HWND, action: Action) {
    match action {
        Action::Off => {}
        Action::Desktop => winrust_common::desktop::toggle(),
        Action::TaskView if !find_other("Shell_TrayWnd").is_null() => keys(&[VK_LWIN, VK_TAB]),
        Action::TaskView => toggle_task_grid(),
        Action::Lock => {
            windows_sys::Win32::System::Shutdown::LockWorkStation();
        }
        // wp 0 is the region pick: the bar's SNIP handler hides the dock corner and opens the overlay
        Action::Snip => {
            PostMessageW(hwnd, SNIP, 0, 0);
        }
        Action::Start => {
            if !start_program::open_chosen() {
                fly::toggle(fly::Kind::Start);
            }
        }
        Action::Quick => fly::toggle(fly::Kind::Quick),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_round_trip_and_unknown_values_are_off() {
        for (v, a) in [(0, Action::Off), (1, Action::Desktop), (2, Action::TaskView), (3, Action::Lock), (4, Action::Snip), (5, Action::Start), (6, Action::Quick)] {
            assert_eq!(Action::from_opt(v), a);
            assert_eq!(a as u32, v);
        }
        assert_eq!(Action::from_opt(7), Action::Off);
        assert_eq!(Action::from_opt(u32::MAX), Action::Off);
    }

    #[test]
    fn the_default_dwell_is_a_rest_not_a_pass_through() {
        assert_eq!(delay_ms(0), 350);
        assert!(delay_ms(1) < delay_ms(0) && delay_ms(0) < delay_ms(2) && delay_ms(2) < delay_ms(3));
        assert_eq!(delay_ms(99), delay_ms(3));
    }

    #[test]
    fn corners_are_found_on_every_monitor_and_only_in_the_corner() {
        let mons = [[0, 0, 1920, 1080], [1920, 0, 3840, 1080], [-1280, 200, 0, 1220]];
        assert_eq!(corner_at(0, 0, &mons, 6), Some((0, 0)));
        assert_eq!(corner_at(1919, 0, &mons, 6), Some((0, 1)));
        assert_eq!(corner_at(0, 1079, &mons, 6), Some((0, 2)));
        assert_eq!(corner_at(1915, 1075, &mons, 6), Some((0, 3)));
        // the shared edge: each side is its own monitor's corner
        assert_eq!(corner_at(1920, 0, &mons, 6), Some((1, 0)));
        assert_eq!(corner_at(3839, 1079, &mons, 6), Some((1, 3)));
        // a monitor left of and below the main one, negative coordinates and all
        assert_eq!(corner_at(-1280, 200, &mons, 6), Some((2, 0)));
        assert_eq!(corner_at(-1, 1219, &mons, 6), Some((2, 3)));
        // along an edge, in the middle, and just outside the zone: no corner
        assert_eq!(corner_at(960, 0, &mons, 6), None);
        assert_eq!(corner_at(0, 540, &mons, 6), None);
        assert_eq!(corner_at(6, 0, &mons, 6), None);
        assert_eq!(corner_at(0, 6, &mons, 6), None);
        assert_eq!(corner_at(5000, 5000, &mons, 6), None);
        assert_eq!(corner_at(0, 0, &[], 6), None);
    }

    #[test]
    fn a_corner_fires_once_per_rest_and_only_after_the_delay() {
        let mut d = Dwell::new();
        let key = Some((0, 0, 1));
        assert!(!d.step(key, 1000, 350)); // just arrived
        assert!(!d.step(key, 1200, 350)); // passing through
        assert!(!d.step(None, 1300, 350)); // left before the delay: nothing
        assert!(!d.step(key, 2000, 350)); // back again: the rest starts over
        assert!(!d.step(key, 2349, 350));
        assert!(d.step(key, 2350, 350)); // rested the whole delay: fire
        assert!(!d.step(key, 3000, 350)); // still resting there: not again
        assert!(!d.step(None, 3100, 350)); // left
        assert!(!d.step(key, 3200, 350));
        assert!(d.step(key, 3550, 350)); // a new rest fires again
    }

    #[test]
    fn moving_to_another_corner_or_changing_the_action_restarts_the_rest() {
        let mut d = Dwell::new();
        assert!(!d.step(Some((0, 0, 1)), 0, 350));
        assert!(!d.step(Some((1, 0, 1)), 300, 350)); // same corner kind, other monitor
        assert!(!d.step(Some((1, 0, 1)), 649, 350));
        assert!(d.step(Some((1, 0, 1)), 650, 350));
        assert!(!d.step(Some((1, 0, 6)), 700, 350)); // the action was changed under the pointer
        assert!(!d.step(Some((1, 0, 6)), 1049, 350));
        assert!(d.step(Some((1, 0, 6)), 1050, 350));
    }
}
