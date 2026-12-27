//! One island state, timer and rendered bitmap. Other monitors only need a layered surface.
use super::*;

thread_local! {
    static MIRRORS: RefCell<Vec<(HWND, [i32; 4])>> = const { RefCell::new(Vec::new()) };
}

pub(super) unsafe fn sync(host: HWND) {
    let mut old = MIRRORS.take();
    let mut next = Vec::new();
    if crate::opt(Opt::IslandAllScreens) != 0 && (on() || hud_on()) {
        let ex = GetWindowLongW(host, GWL_EXSTYLE) as u32;
        for (_, area, _) in crate::barmon::all() {
            if area == crate::barmon::rect() {
                continue;
            }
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
    fn island_is_centered_relative_to_each_monitor() {
        let p = origin([-1920, -300, 0, 780], 200, 12);
        assert_eq!((p.x, p.y), (-1060, -288));
        let p = origin([800, 1080, 2080, 1920], 100, 0);
        assert_eq!((p.x, p.y), (1390, 1080));
    }
}
