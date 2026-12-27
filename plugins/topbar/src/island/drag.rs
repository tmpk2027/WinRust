//! Dragging the island sideways: it stays where it was dropped (screens::offset), a plain
//! click still pins it, and a double click puts it back in the centre.
use super::*;

thread_local! {
    /// A drag in progress: (pointer x at press, offset then, moved past the click threshold).
    static DRAG: Cell<Option<(i32, i32, bool)>> = const { Cell::new(None) };
}

pub(super) unsafe fn begin(h: HWND) {
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    DRAG.set(Some((pt.x, screens::offset(), false)));
    SetCapture(h);
}

pub(super) unsafe fn active() -> bool {
    DRAG.get().is_some()
}

pub(super) unsafe fn moved() {
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    if let Some((x0, off0, _)) = DRAG.get() {
        if (pt.x - x0).abs() >= sc(4) {
            DRAG.set(Some((x0, off0, true)));
            screens::set_offset(off0 + pt.x - x0, false);
            ST.with_borrow_mut(|s| s.dirty = true);
        }
    }
    wake_timer();
}

pub(super) unsafe fn released(h: HWND) {
    if GetCapture() == h {
        ReleaseCapture();
    }
    if let Some((_, _, moved)) = DRAG.take() {
        if moved {
            screens::set_offset(screens::offset(), true);
        } else {
            ST.with_borrow_mut(|s| s.pinned = !s.pinned);
        }
    }
    ST.with_borrow_mut(|s| (s.dirty, s.moved) = (true, now()));
    wake_timer();
}

pub(super) unsafe fn centre() {
    screens::set_offset(0, true);
    ST.with_borrow_mut(|s| s.dirty = true);
    wake_timer();
}

unsafe fn wake_timer() {
    SetTimer(HWND_ISL.load(Relaxed) as HWND, TIMER, FRAME_MS, None);
}
