//! topbar: dragging the bar by an empty spot to another edge, or leaving it floating where it is dropped.
//! (shares main.rs items through `super::*`). The edge itself stays in style's side.txt; only a free
//! (floating) top-left is kept here, in %APPDATA%\topbar-bar-pos.txt, written atomically on release.

use super::*;
use i18n::style::Side;

thread_local! {
    static FREE: Cell<Option<Option<(i32, i32)>>> = const { Cell::new(None) }; // outer None = not read yet
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
}

#[derive(Clone, Copy)]
struct Drag {
    start: (i32, i32), // pointer at the press, screen px
    grab: (i32, i32),  // pointer minus the bar's top-left, kept while the orientation holds
    moved: bool,
}

pub(super) fn movable() -> bool {
    opt(Opt::NoMovableBar) == 0
}

/// A saved free position: "x y", both plausible screen coordinates, anything else is no position.
fn parse_pos(s: &str) -> Option<(i32, i32)> {
    let mut it = s.split_whitespace();
    let (x, y) = (it.next()?.parse::<i32>().ok()?, it.next()?.parse::<i32>().ok()?);
    (it.next().is_none() && (-32768..=32768).contains(&x) && (-32768..=32768).contains(&y)).then_some((x, y))
}

/// The free top-left, if the bar was left floating. Read once; a hand-edited file is taken on restart.
pub(super) fn free_pos() -> Option<(i32, i32)> {
    FREE.with(|f| match f.get() {
        Some(v) => v,
        None => {
            let v = std::fs::read_to_string(appdata_file("topbar-bar-pos.txt")).ok().and_then(|s| parse_pos(&s));
            f.set(Some(v));
            v
        }
    })
}

fn set_free(v: Option<(i32, i32)>, persist: bool) {
    FREE.set(Some(v));
    if persist {
        let file = appdata_file("topbar-bar-pos.txt");
        match v {
            Some((x, y)) => { let _ = i18n::style::write_atomic_bytes(&file, format!("{x} {y}\n").as_bytes()); }
            None => { let _ = std::fs::remove_file(file); }
        }
    }
}

/// Forget a floating spot (an edge was chosen in settings, or the section was reset).
pub(crate) fn forget() {
    set_free(None, true);
}

/// Back to the chosen edge (the settings' "restore default position" also resets the edge itself).
pub(crate) unsafe fn reset_position() {
    set_free(None, true);
    i18n::style::reset_side();
    refresh_buttons();
    second::invalidate();
    relook(true);
}

/// `v` kept inside monitor `m` for a bar of `size`: a dropped, unplugged or shrunk screen can never lose it.
fn clamp_in(v: (i32, i32), size: (i32, i32), m: [i32; 4]) -> (i32, i32) {
    (v.0.clamp(m[0], (m[2] - size.0).max(m[0])), v.1.clamp(m[1], (m[3] - size.1).max(m[1])))
}

/// The free top-left clamped onto the bar's monitor as it is now (display change, unplug, new resolution).
pub(super) unsafe fn free_clamped(size: (i32, i32)) -> Option<(i32, i32)> {
    free_pos().map(|v| clamp_in(v, size, barmon::rect()))
}

/// Which edge the pointer is close enough to snap to: within `zone` px of it, the nearest such edge.
fn snap_edge(pt: (i32, i32), m: [i32; 4], zone: i32) -> Option<Side> {
    [(pt.0 - m[0], Side::Left), (m[2] - 1 - pt.0, Side::Right), (pt.1 - m[1], Side::Top), (m[3] - 1 - pt.1, Side::Bottom)]
        .into_iter()
        .filter(|(d, _)| *d < zone)
        .min_by_key(|(d, _)| *d)
        .map(|(_, s)| s)
}

/// The edge a floating bar of `size` at `pos` hugs: within `gap + zone` of the edge its orientation belongs to.
/// Dropping the bar along the bottom (pointer well above the snap zone, bar clamped to the screen's foot) used to
/// leave it "floating" a hair from the edge — looking docked, but auto-hide never took it. That drop is a snap.
fn hug_edge(pos: (i32, i32), size: (i32, i32), m: [i32; 4], vertical: bool, gap: i32, zone: i32) -> Option<Side> {
    let near = gap + zone;
    if vertical {
        if pos.0 - m[0] <= near { Some(Side::Left) } else if m[2] - (pos.0 + size.0) <= near { Some(Side::Right) } else { None }
    } else if pos.1 - m[1] <= near {
        Some(Side::Top)
    } else if m[3] - (pos.1 + size.1) <= near {
        Some(Side::Bottom)
    } else {
        None
    }
}

/// The screen edge nearest a floating bar's centre: the way it slides out when auto-hide takes it, and the edge
/// whose touch brings it back.
fn nearest_edge(pos: (i32, i32), size: (i32, i32), m: [i32; 4]) -> Side {
    let (cx, cy) = (pos.0 + size.0 / 2, pos.1 + size.1 / 2);
    [(cx - m[0], Side::Left), (m[2] - cx, Side::Right), (cy - m[1], Side::Top), (m[3] - cy, Side::Bottom)]
        .into_iter().min_by_key(|(d, _)| *d).map(|(_, s)| s).unwrap_or(Side::Bottom)
}

/// The bar's size as dragged/placed now.
unsafe fn bar_size() -> (i32, i32) {
    if vert() { (bar_h(), barmon::height()) } else { (bar_x_w().1, bar_h()) }
}

/// Nearest edge of the floating bar, if it is floating.
pub(super) unsafe fn nearest() -> Option<Side> {
    let size = bar_size();
    free_clamped(size).map(|p| nearest_edge(p, size, barmon::rect()))
}

/// The pointer keeps a floating bar (over it while shown) or calls it back (touching its nearest edge while away).
pub(super) unsafe fn over(pt: POINT, shown: bool) -> bool {
    let size = bar_size();
    let Some((x, y)) = free_clamped(size) else { return false };
    if shown && pt.x >= x && pt.x < x + size.0 && pt.y >= y && pt.y < y + size.1 {
        return true;
    }
    let m = barmon::rect();
    match nearest_edge((x, y), size, m) {
        Side::Left => pt.x <= m[0] && pt.y >= m[1] && pt.y < m[3],
        Side::Right => pt.x >= m[2] - 1 && pt.y >= m[1] && pt.y < m[3],
        Side::Top => pt.y <= m[1] && pt.x >= m[0] && pt.x < m[2],
        Side::Bottom => pt.y >= m[3] - 1 && pt.x >= m[0] && pt.x < m[2],
    }
}

unsafe fn cursor() -> (i32, i32) {
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    (pt.x, pt.y)
}

/// A left press on an empty spot: arm a possible drag. True = taken (the click waits for the release).
pub(super) unsafe fn press(hwnd: HWND) -> bool {
    if !movable() {
        return false;
    }
    let pt = cursor();
    let (bx, by) = bar_pos();
    DRAG.set(Some(Drag { start: pt, grab: (pt.0 - bx, pt.1 - by), moved: false }));
    SetCapture(hwnd);
    true
}

/// Pointer moved with the button down. True = the bar is being dragged (hover and clicks stand down).
pub(super) unsafe fn track(hwnd: HWND) -> bool {
    let Some(mut d) = DRAG.get() else { return false };
    let pt = cursor();
    if !d.moved {
        if (pt.0 - d.start.0).abs().max((pt.1 - d.start.1).abs()) < sc(6).max(4) {
            return true; // still a click, not a drag yet
        }
        d.moved = true;
        hide_tip(hwnd);
        thumbs::hide_preview();
        fly::close_now();
    }
    let m = barmon::rect();
    match snap_edge(pt, m, sc(28).max(16)) {
        Some(side) if free_pos().is_some() || i18n::style::side() != side => {
            // snapped: the edge (and with it the orientation, the reserved strip and the second bars) changes live
            set_free(None, true);
            i18n::style::set_side(side);
            refresh_buttons();
            second::invalidate();
            place(hwnd);
            let (bx, by) = bar_pos();
            d.grab = (pt.0 - bx, pt.1 - by);
        }
        Some(_) => {}
        None => {
            let size = if vert() { (bar_h(), barmon::height()) } else { (bar_x_w().1, bar_h()) };
            let was_edge = free_pos().is_none();
            set_free(Some(clamp_in((pt.0 - d.grab.0, pt.1 - d.grab.1), size, m)), false);
            if was_edge {
                place(hwnd); // leaving the edge gives the reserved strip back at once
            } else {
                let (x, y) = free_pos().unwrap_or((m[0], m[1]));
                SetWindowPos(hwnd, HWND_TOPMOST, x, y, size.0, size.1, SWP_NOACTIVATE | SWP_NOZORDER);
            }
        }
    }
    DRAG.set(Some(d));
    InvalidateRect(hwnd, null(), 0);
    true
}

/// The button came up (or capture was lost): remember where the bar was left. None = no press was armed.
pub(super) unsafe fn release(hwnd: HWND) -> Option<bool> {
    let d = DRAG.take()?;
    ReleaseCapture();
    if d.moved {
        // dropped hugging its edge: that is a snap, not a float (a float there never auto-hid)
        let hug = free_pos().and_then(|p| hug_edge(p, bar_size(), barmon::rect(), vert(), dock_gap(), sc(10)));
        match hug {
            Some(side) => {
                set_free(None, true);
                i18n::style::set_side(side);
                refresh_buttons();
                second::invalidate();
            }
            None => set_free(free_pos(), true), // the free spot, or no file when it snapped to an edge
        }
        place(hwnd);
        InvalidateRect(hwnd, null(), 0);
    }
    Some(d.moved)
}

#[cfg(test)]
mod tests {
    use super::{clamp_in, hug_edge, nearest_edge, parse_pos, snap_edge};
    use crate::i18n::style::Side;

    #[test]
    fn a_saved_position_is_two_plausible_numbers_or_nothing() {
        assert_eq!(parse_pos("120 40\n"), Some((120, 40)));
        assert_eq!(parse_pos("-1920 0"), Some((-1920, 0)));
        assert_eq!(parse_pos(""), None);
        assert_eq!(parse_pos("120"), None);
        assert_eq!(parse_pos("120 40 9"), None);
        assert_eq!(parse_pos("left top"), None);
        assert_eq!(parse_pos("999999 0"), None);
    }

    #[test]
    fn a_free_bar_is_pulled_back_onto_its_monitor() {
        let m = [0, 0, 1920, 1080];
        assert_eq!(clamp_in((300, 200), (900, 56), m), (300, 200));
        assert_eq!(clamp_in((-500, 2000), (900, 56), m), (0, 1024)); // dragged out / the screen shrank
        assert_eq!(clamp_in((5000, -9), (56, 1080), m), (1864, 0)); // a vertical bar on an unplugged monitor
        assert_eq!(clamp_in((10, 10), (3840, 56), m), (0, 10)); // wider than the monitor: pinned, never lost
    }

    #[test]
    fn a_bar_dropped_hugging_its_edge_snaps_instead_of_floating() {
        let m = [0, 0, 1920, 1080];
        // dragged along the bottom, clamped to the foot (gap 10, zone 10): a snap, so auto-hide still works
        assert_eq!(hug_edge((100, 1080 - 56), (1728, 56), m, false, 10, 10), Some(Side::Bottom));
        assert_eq!(hug_edge((100, 1080 - 56 - 10), (1728, 56), m, false, 10, 10), Some(Side::Bottom)); // resting at the dock gap
        assert_eq!(hug_edge((100, 900), (1728, 56), m, false, 10, 10), None); // truly floating
        assert_eq!(hug_edge((100, 4), (1728, 56), m, false, 10, 10), Some(Side::Top));
        assert_eq!(hug_edge((2, 0), (56, 1080), m, true, 0, 10), Some(Side::Left));
        assert_eq!(hug_edge((1920 - 56, 0), (56, 1080), m, true, 0, 10), Some(Side::Right));
        // a vertical bar spans the height: touching top/bottom is not a hug
        assert_eq!(hug_edge((900, 0), (56, 1080), m, true, 0, 10), None);
    }

    #[test]
    fn a_floating_bar_slides_out_toward_its_nearest_edge() {
        let m = [0, 0, 1920, 1080];
        assert_eq!(nearest_edge((100, 950), (1728, 56), m), Side::Bottom);
        assert_eq!(nearest_edge((100, 60), (1728, 56), m), Side::Top);
        assert_eq!(nearest_edge((40, 200), (56, 600), m), Side::Left);
        assert_eq!(nearest_edge((1820, 200), (56, 600), m), Side::Right);
    }

    #[test]
    fn the_pointer_snaps_to_the_nearest_edge_only_when_close() {
        let m = [0, 0, 1920, 1080];
        assert_eq!(snap_edge((960, 540), m, 28), None); // the middle floats
        assert_eq!(snap_edge((960, 3), m, 28), Some(Side::Top));
        assert_eq!(snap_edge((960, 1079), m, 28), Some(Side::Bottom));
        assert_eq!(snap_edge((2, 540), m, 28), Some(Side::Left));
        assert_eq!(snap_edge((1918, 540), m, 28), Some(Side::Right));
        assert_eq!(snap_edge((4, 20), m, 28), Some(Side::Left)); // a corner takes the nearer edge
    }
}
