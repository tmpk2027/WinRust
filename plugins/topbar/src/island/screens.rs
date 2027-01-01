//! One island state, timer and rendered bitmap. Other monitors only need a layered surface.
use super::*;

thread_local! {
    static MIRRORS: RefCell<Vec<(HWND, [i32; 4])>> = const { RefCell::new(Vec::new()) };
    static HOST_AREA: Cell<Option<[i32; 4]>> = const { Cell::new(None) }; // follow mode: the screen the island last moved to
    static DWELL: Cell<Option<([i32; 4], u64)>> = const { Cell::new(None) }; // follow mode: (screen pushed at, since when)
    static MONS: RefCell<(u64, Vec<(String, [i32; 4], bool)>)> = const { RefCell::new((0, Vec::new())) };
    static CHOICE: RefCell<(u64, Option<String>)> = const { RefCell::new((0, None)) };
}

/// The LiquidNotch presets and follow/chosen screen are an optional
/// component (`liquid-island` in the installer, bulk: false): without its marker those
/// settings stay dormant (the island's capsule/panel sizes are always settable). Cached a second:
/// the scales and the host screen ask per frame. Uninstalling removes the marker; the form
/// choices themselves stay on disk and come back if the component is installed again.
pub(crate) fn installed() -> bool {
    static ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    static AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let t = now();
    if AT.load(Relaxed) == 0 || t.saturating_sub(AT.load(Relaxed)) >= 1000 {
        ON.store(winrust_common::install::component_path(r"liquid-island\liquid-island.txt").is_file(), Relaxed);
        AT.store(t, Relaxed);
    }
    ON.load(Relaxed)
}

/// How long the pointer must rest pushed against another screen's top edge before the island
/// follows it there: passing through that edge on the way up must not drag the island along.
const PUSH_MS: u64 = 350;

/// Every monitor, re-read at most once a second: `each` runs per frame and per pointer poll,
/// and enumerating displays that often is work for nothing. A replug shows within a second.
fn mons() -> Vec<(String, [i32; 4], bool)> {
    MONS.with_borrow_mut(|(at, list)| {
        if list.is_empty() || now().saturating_sub(*at) >= 1000 {
            *list = unsafe { crate::barmon::all() };
            *at = now();
        }
        list.clone()
    })
}

/// The display the user picked for the island (its stable key, like the bar's monitor choice),
/// kept in topbar-island-monitor.txt; None = never picked. Re-read at most once a second, so a
/// choice written by the Settings program is picked up without a restart.
pub(crate) fn screen_choice() -> Option<String> {
    CHOICE.with_borrow_mut(|(at, choice)| {
        if *at == 0 || now().saturating_sub(*at) >= 1000 {
            *choice = std::fs::read_to_string(crate::appdata_file("topbar-island-monitor.txt")).ok()
                .map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            *at = now();
        }
        choice.clone()
    })
}

/// Picks the island's display by GDI name ("" clears the pick), stored by stable key so a replug
/// that renumbers the GDI names still finds the same screen. False when the file could not be
/// written: the caller says so instead of pretending the choice stuck.
pub(crate) fn set_screen_choice(dev: &str) -> bool {
    let stored = if dev.is_empty() { String::new() } else { crate::barmon::key_of(&dev.encode_utf16().chain([0]).collect::<Vec<_>>()) };
    let file = crate::appdata_file("topbar-island-monitor.txt");
    let saved = if stored.is_empty() {
        std::fs::remove_file(&file).is_ok() || !file.exists()
    } else {
        winrust_common::style::write_atomic_bytes(&file, stored.as_bytes()).is_ok()
    };
    if saved {
        CHOICE.with_borrow_mut(|(at, choice)| { *at = now(); *choice = (!stored.is_empty()).then_some(stored); });
    }
    saved
}

/// The picked display's area, or `fallback` while it is away (it returns when the display does,
/// the choice itself is kept) or was never picked.
pub(super) fn chosen_area(choice: Option<&str>, mons: &[(String, [i32; 4], bool)], fallback: [i32; 4]) -> [i32; 4] {
    choice.and_then(|c| mons.iter().find(|m| crate::barmon::matches(&m.0, c))).map_or(fallback, |m| m.1)
}

/// The other screen whose top edge the pointer is pushed against now, if any: inside its width
/// and within `strip` px of its top. The island's own screen is never a target.
pub(super) fn push_target(pt: (i32, i32), areas: impl IntoIterator<Item = [i32; 4]>, current: [i32; 4], strip: i32) -> Option<[i32; 4]> {
    areas.into_iter().find(|a| *a != current && pt.0 >= a[0] && pt.0 < a[2] && pt.1 >= a[1] && pt.1 - a[1] <= strip)
}

/// One dwell step: ready only after the same target has been pushed at for PUSH_MS without a
/// break; leaving the edge or switching screens starts the wait over.
pub(super) fn dwell_ready(prev: Option<([i32; 4], u64)>, target: Option<[i32; 4]>, t: u64) -> (bool, Option<([i32; 4], u64)>) {
    match target {
        None => (false, None),
        Some(area) => match prev {
            Some((a, since)) if a == area => (t.saturating_sub(since) >= PUSH_MS, Some((area, since))),
            _ => (false, Some((area, t))),
        },
    }
}

/// The screen the island itself stands on (IslandScreenMode): 0 the bar's monitor, as always;
/// 1 the screen the pointer last pushed to the top of; 2 the picked display. Mirrors (all
/// screens) stand on the rest. A screen that went away falls back to the bar's monitor.
pub(super) fn host_area() -> [i32; 4] {
    match if installed() { crate::opt(Opt::IslandScreenMode) } else { 0 } {
        1 => HOST_AREA.get().filter(|a| mons().iter().any(|m| m.1 == *a)).unwrap_or_else(crate::barmon::rect),
        2 => chosen_area(screen_choice().as_deref(), &mons(), crate::barmon::rect()),
        _ => crate::barmon::rect(),
    }
}

/// Follow mode's migration, asked wherever the island is placed or hit-tested (the pointer poll
/// and every frame): only a sustained push at another screen's top moves the island there.
fn follow_step() -> bool {
    if !installed() || crate::opt(Opt::IslandScreenMode) != 1 {
        DWELL.set(None);
        return false;
    }
    let mut pt: POINT = unsafe { zeroed() };
    unsafe { GetCursorPos(&mut pt) };
    let target = push_target((pt.x, pt.y), mons().into_iter().map(|m| m.1), host_area(), sc(2).max(2));
    let (ready, dwell) = dwell_ready(DWELL.get(), target, now());
    DWELL.set(dwell);
    if ready {
        HOST_AREA.set(target);
        DWELL.set(None);
    }
    ready
}

/// The monitor areas that get a mirror island: every area except the host monitor's own and
/// duplicates. A cloned/virtual display can report the host area again (or one overlapping it),
/// which used to draw a second island on the same screen next to the host one.
pub(super) fn mirror_areas(host: [i32; 4], areas: impl IntoIterator<Item = [i32; 4]>) -> Vec<[i32; 4]> {
    let overlaps = |a: [i32; 4], b: [i32; 4]| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];
    let mut out: Vec<[i32; 4]> = Vec::new();
    for area in areas {
        if area[2] <= area[0] || area[3] <= area[1] || overlaps(area, host) || out.contains(&area) {
            continue;
        }
        out.push(area);
    }
    out
}

/// Pids of island windows that are not ours: a stale topbar left by an uninstall/reinstall
/// (its mutex lived in another session or it hung through the kill) draws a second island
/// next to ours — the stats pill of the old copy beside the expanded island of the new one.
pub(super) fn foreign_pids(mine: u32, windows: impl IntoIterator<Item = u32>) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for pid in windows {
        if pid > 4 && pid != mine && !out.contains(&pid) {
            out.push(pid);
        }
    }
    out
}

/// Ends stale topbar copies that still own an island window, so exactly one island stands.
/// Only a process whose image really is topbar.exe is touched; anything else squatting on
/// the class name just gets its window closed.
pub(super) unsafe fn close_foreign() {
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> i32 {
        let mut cls = [0u16; 32];
        let n = GetClassNameW(h, cls.as_mut_ptr(), cls.len() as i32).max(0) as usize;
        if String::from_utf16_lossy(&cls[..n]) == CLASS {
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, &mut pid);
            (*(lp as *mut Vec<(HWND, u32)>)).push((h, pid));
        }
        1
    }
    let mut found: Vec<(HWND, u32)> = Vec::new();
    EnumWindows(Some(each), &mut found as *mut _ as LPARAM);
    let mine = windows_sys::Win32::System::Threading::GetCurrentProcessId();
    for pid in foreign_pids(mine, found.iter().map(|&(_, p)| p)) {
        for &(h, p) in &found {
            if p == pid {
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
        }
        // PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION
        let proc = OpenProcess(0x0001 | 0x1000, 0, pid);
        if !proc.is_null() {
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            let is_topbar = QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut len) != 0
                && String::from_utf16_lossy(&buf[..len as usize]).to_lowercase().ends_with("\\topbar.exe");
            if is_topbar {
                TerminateProcess(proc, 1);
            }
            CloseHandle(proc);
        }
    }
}

pub(super) unsafe fn sync(host: HWND) {
    let mut old = MIRRORS.take();
    let mut next = Vec::new();
    if crate::opt(Opt::IslandAllScreens) != 0 && (on() || hud_on()) {
        let ex = GetWindowLongW(host, GWL_EXSTYLE) as u32;
        for area in mirror_areas(host_area(), mons().into_iter().map(|m| m.1)) {
            let h = old.pop().map(|p| p.0).unwrap_or_else(|| {
                CreateWindowExW(ex, wide(CLASS).as_ptr(), null(), WS_POPUP, 0, 0, 1, 1,
                    null_mut(), null_mut(), GetModuleHandleW(null()), null())
            });
            if !h.is_null() {
                frameless(h); // mirrors too: a mirror kept DWM's frame as a black outline
                next.push((h, area));
            }
        }
    }
    MIRRORS.set(next);
    for (h, _) in old {
        DestroyWindow(h);
    }
}

pub(super) fn each(host: HWND, mut visit: impl FnMut(HWND, [i32; 4])) {
    if follow_step() {
        unsafe { sync(host) }; // the mirrors stand on the other screens: the old host gets one, the new host loses its
    }
    visit(host, host_area());
    MIRRORS.with_borrow(|list| {
        for &(h, area) in list {
            visit(h, area);
        }
    });
}

pub(super) unsafe fn hide(host: HWND) {
    each(host, |h, _| { ShowWindow(h, SW_HIDE); });
}

thread_local! {
    /// How far the user dragged the island from the centre, kept in topbar-island-x.txt.
    static OFFSET: Cell<Option<i32>> = const { Cell::new(None) };
}

pub(super) fn offset() -> i32 {
    OFFSET.with(|o| match o.get() {
        Some(v) => v,
        None => {
            let v = std::fs::read_to_string(crate::appdata_file("topbar-island-x.txt")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
            o.set(Some(v));
            v
        }
    })
}

pub(super) fn set_offset(v: i32, save: bool) {
    OFFSET.with(|o| o.set(Some(v)));
    if save {
        let _ = std::fs::write(crate::appdata_file("topbar-island-x.txt"), v.to_string());
        // and on this screen in the topology, as a share of its width: unplugging it, or
        // changing its resolution/DPI, brings the island back at the same relative spot
        crate::second::topology::set_island_px(host_area(), v);
    }
}

pub(super) fn origin(area: [i32; 4], width: i32, gap: i32) -> POINT {
    let room = ((area[2] - area[0] - width) / 2).max(0);
    // this screen's remembered offset (rescaled to its size now); the old single
    // pixel offset only for a screen the topology has never seen
    let off = crate::second::topology::island_px(area).unwrap_or_else(offset);
    POINT { x: area[0] + room + off.clamp(-room, room), y: area[1] + gap }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrors_skip_the_host_monitor_and_duplicates() {
        let host = [0, 0, 1920, 1080];
        let areas = [host, [1920, 0, 4480, 1440], [1920, 0, 4480, 1440], [0, 0, 1920, 1040], [-1920, 0, 0, 1080], [0, 0, 0, 0]];
        assert_eq!(mirror_areas(host, areas), [[1920, 0, 4480, 1440], [-1920, 0, 0, 1080]]);
        assert!(mirror_areas(host, [host]).is_empty(), "one monitor: only the host island");
    }

    #[test]
    fn foreign_islands_are_the_other_topbar_pids_once() {
        assert_eq!(foreign_pids(100, [100, 200, 200, 0, 4, 300]), [200, 300]);
        assert!(foreign_pids(100, [100, 100]).is_empty(), "only our own island: nothing to close");
    }

    #[test]
    fn island_is_centered_relative_to_each_monitor() {
        let p = origin([-1920, -300, 0, 780], 200, 12);
        assert_eq!((p.x, p.y), (-1060, -288));
        let p = origin([800, 1080, 2080, 1920], 100, 0);
        assert_eq!((p.x, p.y), (1390, 1080));
    }

    #[test]
    fn follow_moves_only_on_a_sustained_push_at_another_screens_top() {
        let (a, b) = ([0, 0, 1920, 1080], [1920, 0, 4480, 1440]);
        assert_eq!(push_target((2000, 0), [a, b], a, 2), Some(b)); // pushed at b's top edge
        assert_eq!(push_target((2000, 40), [a, b], a, 2), None); // merely on b is not a push
        assert_eq!(push_target((960, 0), [a, b], a, 2), None); // its own screen's top: stays
        assert_eq!(push_target((5000, 0), [a, b], a, 2), None); // past every screen
        let (ready, dwell) = dwell_ready(None, Some(b), 1000);
        assert!(!ready);
        let (ready, dwell) = dwell_ready(dwell, Some(b), 1000 + PUSH_MS - 1);
        assert!(!ready, "a pass through the edge must not drag the island");
        assert!(dwell_ready(dwell, Some(b), 1000 + PUSH_MS).0);
        // leaving the edge, or pushing at a third screen, starts the wait over
        assert_eq!(dwell_ready(dwell, None, 2000), (false, None));
        assert!(!dwell_ready(dwell, Some(a), 2000).0);
    }

    #[test]
    fn a_chosen_display_that_is_away_falls_back_and_returns() {
        let mons = vec![("\\\\.\\DISPLAY1".to_string(), [0, 0, 1920, 1080], true), ("\\\\.\\DISPLAY2".to_string(), [1920, 0, 4480, 1440], false)];
        assert_eq!(chosen_area(Some("\\\\.\\DISPLAY2"), &mons, [0, 0, 1920, 1080]), [1920, 0, 4480, 1440]);
        assert_eq!(chosen_area(Some("\\\\.\\DISPLAY9"), &mons, [0, 0, 1920, 1080]), [0, 0, 1920, 1080]);
        assert_eq!(chosen_area(None, &mons, [0, 0, 1920, 1080]), [0, 0, 1920, 1080]);
    }
}
