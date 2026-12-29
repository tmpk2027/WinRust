//! One island state, timer and rendered bitmap. Other monitors only need a layered surface.
use super::*;

thread_local! {
    static MIRRORS: RefCell<Vec<(HWND, [i32; 4])>> = const { RefCell::new(Vec::new()) };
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
        for area in mirror_areas(crate::barmon::rect(), crate::barmon::all().into_iter().map(|m| m.1)) {
            let h = old.pop().map(|p| p.0).unwrap_or_else(|| {
                CreateWindowExW(ex, wide(CLASS).as_ptr(), null(), WS_POPUP, 0, 0, 1, 1,
                    null_mut(), null_mut(), GetModuleHandleW(null()), null())
            });
            if !h.is_null() {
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
    visit(host, crate::barmon::rect());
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
    }
}

pub(super) fn origin(area: [i32; 4], width: i32, gap: i32) -> POINT {
    let room = ((area[2] - area[0] - width) / 2).max(0);
    POINT { x: area[0] + room + offset().clamp(-room, room), y: area[1] + gap }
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
}
