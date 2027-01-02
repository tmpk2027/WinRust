//! Pointer control of desktop boxes: clicks, tab switching, wheel scrolling
//! inside a box whose content overflows, drag-the-edge resizing, the box
//! right-click menu, and blank double-click hiding/showing every box.
//! Layout itself lives in grouped.rs; partition config logic in
//! desktop/partition.rs, menus in desktop/boxmenu.rs.
use super::*;
use super::grouped::{BOX_VIEWS, BoxView};
use std::collections::HashMap;

thread_local! {
    static SELECTED_ITEM: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    /// Per-box wheel scroll: unit key -> (row offset, accumulated wheel delta).
    static SCROLL: RefCell<HashMap<String, (i32, i32)>> = RefCell::new(HashMap::new());
    /// A box resize by its right/bottom edge: (key, press point, box col/row,
    /// original cols/rows, cell w/h, grid bounds, size entry before, grabbed edges).
    /// Box lit by a drag hovering over it (流光 drop feedback), peek-expanded
    /// collapsed box (hover reveal), and focus-dimmed others (聚焦此盒).
    static DROP_LIT: RefCell<Option<String>> = const { RefCell::new(None) };
    static PEEK: RefCell<Option<String>> = const { RefCell::new(None) };
    static FOCUS: RefCell<Option<String>> = const { RefCell::new(None) };
    static BOX_RESIZE: RefCell<Option<(String, (i32, i32), (i32, i32), (i32, i32), (i32, i32), (i32, i32, i32, i32), Option<(i32, i32)>, (bool, bool))>> = const { RefCell::new(None) };
}

pub(crate) fn selected_item() -> Option<PathBuf> { SELECTED_ITEM.with_borrow(|s| s.clone()) }

/// The scroll offset layout should use for a box, clamped to its content;
/// also returns the maximum offset (0 = everything fits, no scrolling).
pub(super) fn scroll_offset(key: &str, total: usize, cols: i32, rows: i32) -> (i32, i32) {
    let want = SCROLL.with_borrow(|s| s.get(key).map_or(0, |v| v.0));
    let (scroll, max) = crate::desktop::partition::scroll_range(total, cols, rows, want);
    if scroll != want { SCROLL.with_borrow_mut(|s| { s.entry(key.into()).or_default().0 = scroll; }); }
    (scroll, max)
}

pub(crate) fn rename_scroll(old: &str, new: &str) {
    SCROLL.with_borrow_mut(|s| if let Some(v) = s.remove(old) { s.entry(new.into()).or_insert(v); });
}

pub(crate) fn drop_scroll(key: &str) { SCROLL.with_borrow_mut(|s| { s.remove(key); }); }

/// Drag-over 流光 feedback: light the box under a screen point (own icon
/// drags and external file drags alike); None clears it.
pub(crate) fn set_drop_lit(list: HWND, screen_pt: Option<(i32, i32)>) {
    let key = screen_pt.and_then(|(x, y)| {
        let mut pt = POINT { x, y };
        unsafe { ScreenToClient(list, &mut pt) };
        box_at((pt.x, pt.y)).map(|v| v.key)
    });
    if DROP_LIT.with_borrow(|d| *d != key) {
        DROP_LIT.with_borrow_mut(|d| *d = key);
        unsafe { desk_alpha::request_render(list) };
    }
}

pub(crate) fn drop_lit_key() -> Option<String> { DROP_LIT.with_borrow(|d| d.clone()) }
pub(crate) fn peek_key() -> Option<String> { PEEK.with_borrow(|d| d.clone()) }
pub(crate) fn focus_key() -> Option<String> { FOCUS.with_borrow(|d| d.clone()) }

pub(crate) fn toggle_focus(list: HWND, key: &str) {
    FOCUS.with_borrow_mut(|f| *f = if f.as_deref() == Some(key) { None } else { Some(key.into()) });
    unsafe { desk_alpha::request_render(list) };
}

/// Hovering a collapsed capsule peeks it open (layout only, the stored
/// collapsed state is untouched); moving off the peeked box folds it back.
pub(crate) fn box_hover(list: HWND, pt: (i32, i32)) {
    let peek = peek_key();
    if let Some(key) = &peek {
        let inside = BOX_VIEWS.with_borrow(|b| b.iter().find(|v| &v.key == key).is_some_and(|v| in_rect(pt, v.rect)));
        if inside { return; }
    }
    let next = box_at(pt).filter(|v| v.collapsed).map(|v| v.key);
    if next != peek {
        PEEK.with_borrow_mut(|p| *p = next);
        relayout(list);
        unsafe { desk_alpha::request_render(list) };
    }
}

fn in_rect(pt: (i32, i32), r: (i32, i32, i32, i32)) -> bool {
    pt.0 >= r.0 && pt.0 < r.2 && pt.1 >= r.1 && pt.1 < r.3
}

/// The box under a list-coords point, for drag-into-box and clicks.
pub(crate) fn box_at(pt: (i32, i32)) -> Option<BoxView> {
    BOX_VIEWS.with_borrow(|b| b.iter().find(|v| in_rect(pt, v.rect)).cloned())
}

/// Lightweight drop target of the box under a point: (mapped folder, group).
pub(crate) fn box_drop_at(pt: (i32, i32)) -> Option<(Option<PathBuf>, Option<String>)> {
    BOX_VIEWS.with_borrow(|b| {
        let v = b.iter().find(|v| in_rect(pt, v.rect))?;
        // dropping on a tab pill lands in that tab, active or not
        if let Some(tab) = v.tabs.iter().find(|t| in_rect(pt, t.rect)) {
            return Some((tab.folder.clone(), tab.group.clone()));
        }
        Some((v.folder.clone(), v.group.clone()))
    })
}

/// Left click inside a box where no desktop icon is hit: switch tab, select a
/// folder item, or just take the click (no marquee through a box). True = taken.
/// Title-row clicks outside tab pills fall through to box dragging.
fn box_click(list: HWND, pt: (i32, i32)) -> bool {
    let Some(view) = box_at(pt) else { return false };
    if let Some(tab) = view.tabs.iter().find(|t| in_rect(pt, t.rect)) {
        if !tab.active {
            let mut cfg = crate::desktop::groups::load_cfg();
            cfg.active_tab.insert(view.key.clone(), tab.key.clone());
            crate::desktop::groups::save_cfg(&cfg);
            relayout(list);
            unsafe { desk_alpha::request_render(list) };
        }
        return true;
    }
    if pt.1 < view.title_bot { return false; } // title row: box drag territory
    if let Some(item) = view.items.iter().find(|i| in_rect(pt, i.rect)) {
        SELECTED_ITEM.with_borrow_mut(|s| *s = Some(item.path.clone()));
        unsafe { desk_alpha::request_render(list) };
    }
    true
}

/// Double click inside a box: open the folder item, or the mapped folder itself
/// on empty box space. On blank desktop (no box, grouping on) it hides or
/// shows every box instead — blank double-click had no other job. True = taken.
pub(crate) fn box_dblclick(list: HWND, pt: (i32, i32)) -> bool {
    let Some(view) = box_at(pt) else {
        let mut cfg = crate::desktop::groups::load_cfg();
        if cfg.enabled {
            cfg.boxes_hidden = !cfg.boxes_hidden;
            crate::desktop::groups::save_cfg(&cfg);
            relayout(list);
            unsafe { desk_alpha::request_render(list) };
            return true;
        }
        return false;
    };
    if view.tabs.iter().any(|t| in_rect(pt, t.rect)) { return true; }
    if let Some(item) = view.items.iter().find(|i| in_rect(pt, i.rect)) {
        crate::desktop::folderbox::open_path(list, &item.path);
        return true;
    }
    if let Some(folder) = &view.folder {
        crate::desktop::folderbox::open_path(list, folder);
    }
    true
}

/// Which resize edges a point grabs: (right, bottom). The strip straddles the
/// box border so it can be caught from just inside or just outside.
fn resize_edges(view: &BoxView, pt: (i32, i32)) -> (bool, bool) {
    let strip = crate::ui::sc(8).max(6);
    let (l, t, r, b) = view.rect;
    let right = pt.0 >= r - strip && pt.0 < r + strip / 2 && pt.1 >= t && pt.1 < b + strip / 2;
    let bottom = !view.collapsed && pt.1 >= b - strip && pt.1 < b + strip / 2 && pt.0 >= l && pt.0 < r + strip / 2;
    (right, bottom)
}

fn box_resize_begin(pt: (i32, i32)) -> bool {
    if !crate::desktop::groups::groups_active() { return false; }
    let Some(view) = BOX_VIEWS.with_borrow(|b| b.iter().find(|v| resize_edges(v, pt) != (false, false)).cloned()) else { return false };
    let orig_rows = if view.collapsed {
        1 + ((view.total.max(1) as i32) + view.cols - 1) / view.cols.max(1)
    } else { view.rows };
    let cfg = crate::desktop::groups::load_cfg();
    let before = cfg.sizes.get(&view.key).copied();
    let edges = resize_edges(&view, pt);
    BOX_RESIZE.with_borrow_mut(|d| *d = Some((view.key.clone(), pt, (view.col, view.row), (view.cols, orig_rows), view.cell, view.bounds, before, edges)));
    true
}

fn box_resize_move(list: HWND, pt: (i32, i32)) -> bool {
    let Some((key, start, at, orig, cell, bounds, _, (right, bottom))) = BOX_RESIZE.with_borrow(|d| d.clone()) else { return false };
    let dc = if right { ((pt.0 - start.0) as f32 / cell.0.max(1) as f32).round() as i32 } else { 0 };
    let dr = if bottom { ((pt.1 - start.1) as f32 / cell.1.max(1) as f32).round() as i32 } else { 0 };
    let cols = (orig.0 + dc).clamp(2, (bounds.2 - at.0 + 1).max(2));
    let rows = (orig.1 + dr).clamp(2, (bounds.3 - at.1 + 1).max(2));
    let mut cfg = crate::desktop::groups::load_cfg();
    if cfg.sizes.get(&key) == Some(&(cols, rows)) { return true; }
    cfg.sizes.insert(key, (cols, rows));
    crate::desktop::groups::save_cfg(&cfg);
    relayout(list);
    true
}

fn box_resize_end() -> bool { BOX_RESIZE.with_borrow_mut(|d| d.take().is_some()) }

/// Esc during a resize puts the stored size back as it was.
fn box_resize_cancel(list: HWND) -> bool {
    let Some((key, _, _, _, _, _, before, _)) = BOX_RESIZE.with_borrow_mut(|d| d.take()) else { return false };
    let mut cfg = crate::desktop::groups::load_cfg();
    match before { Some(v) => { cfg.sizes.insert(key, v); } None => { cfg.sizes.remove(&key); } }
    crate::desktop::groups::save_cfg(&cfg);
    relayout(list);
    true
}

/// Left press where no icon is hit: resize edge first, then box click, then
/// title drag. True = taken (the caller captures when box_captured()).
pub(crate) fn box_press(list: HWND, pt: (i32, i32)) -> bool {
    box_resize_begin(pt) || box_click(list, pt) || super::grouped::box_drag_begin(list, pt)
}

pub(crate) fn box_captured() -> bool {
    BOX_RESIZE.with_borrow(|d| d.is_some()) || super::grouped::box_dragging()
}

pub(crate) fn box_pointer_move(list: HWND, pt: (i32, i32)) -> bool {
    if box_resize_move(list, pt) { return true; }
    if super::grouped::box_dragging() { super::grouped::box_drag_move(list, pt); return true; }
    false
}

/// Button up / capture lost. A title press that never moved is a click:
/// collapse or expand the box (grouped::box_drag_end decides).
pub(crate) fn box_pointer_up(list: HWND, pt: Option<(i32, i32)>) -> bool {
    box_resize_end() || super::grouped::box_drag_end(list, pt)
}

pub(crate) fn box_pointer_cancel(list: HWND) -> bool {
    box_resize_cancel(list) || super::grouped::box_drag_cancel(list)
}

/// Right click on a box (no icon hit): the box menu. True = taken, so the
/// desktop background menu does not also open.
pub(crate) fn box_context(list: HWND, pt: (i32, i32)) -> bool {
    let Some(view) = box_at(pt) else { return false };
    let mut screen = POINT { x: pt.0, y: pt.1 };
    unsafe { ClientToScreen(list, &mut screen) };
    crate::desktop::boxmenu::box_menu(unsafe { GetParent(list) }, list, &view, screen);
    true
}

/// WM_MOUSEWHEEL / WM_SETCURSOR over the desktop list. Some(result) = handled
/// here; None = not ours (Ctrl+wheel zoom, a box with nothing to scroll, a
/// box already at its scroll end, blank desktop) and the caller passes it on.
pub(crate) fn box_wheel_cursor(list: HWND, m: u32, wp: usize, lp: isize) -> Option<isize> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IDC_SIZENWSE, IDC_SIZENS, IDC_SIZEWE, LoadCursorW, SetCursor, WM_MOUSEWHEEL, WM_SETCURSOR};
    if m == WM_SETCURSOR {
        if (lp & 0xffff) != 1 { return None; } // HTCLIENT only
        let mut pt = POINT { x: 0, y: 0 };
        unsafe { GetCursorPos(&mut pt); ScreenToClient(list, &mut pt) };
        let view = BOX_VIEWS.with_borrow(|b| b.iter().find(|v| resize_edges(v, (pt.x, pt.y)) != (false, false)).cloned())?;
        let (right, bottom) = resize_edges(&view, (pt.x, pt.y));
        let id = match (right, bottom) { (true, true) => IDC_SIZENWSE, (true, false) => IDC_SIZEWE, _ => IDC_SIZENS };
        unsafe { SetCursor(LoadCursorW(ptr::null_mut(), id)) };
        return Some(1);
    }
    if m != WM_MOUSEWHEEL || wp & 0x0008 != 0 { return None; } // Ctrl+wheel is not box scrolling
    let mut pt = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
    unsafe { ScreenToClient(list, &mut pt) };
    let view = box_at((pt.x, pt.y))?;
    if view.collapsed || view.max_scroll <= 0 { return None; }
    let delta = ((wp >> 16) & 0xffff) as i16 as i32;
    let (scroll, accum) = SCROLL.with_borrow(|s| s.get(&view.key).copied().unwrap_or((view.scroll, 0)));
    let accum = accum + delta;
    let step = -(accum / 120); // wheel up (positive) scrolls the content up
    if step == 0 {
        SCROLL.with_borrow_mut(|s| { s.insert(view.key.clone(), (scroll, accum)); });
        return Some(0); // trackpad trickle over a scrollable box: keep accumulating
    }
    let next = (scroll + step).clamp(0, view.max_scroll);
    SCROLL.with_borrow_mut(|s| { s.insert(view.key.clone(), (next, accum % 120)); });
    if next == scroll { return None; } // at the end: do not swallow the wheel
    relayout(list);
    unsafe { desk_alpha::request_render(list) };
    Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(rect: (i32, i32, i32, i32)) -> BoxView {
        BoxView {
            key: "Work".into(), title: "Work".into(), rect, title_bot: rect.1 + 90, collapsed: false,
            tabs: Vec::new(), items: Vec::new(), folder: None, group: Some("Work".into()), total: 0,
            partition: Some("Work".into()), peeked: false, col: 0, row: 0, cols: 2, rows: 2, cell: (80, 90),
            bounds: (0, 0, 15, 8), scroll: 0, max_scroll: 0,
        }
    }

    #[test]
    fn resize_edges_grab_right_bottom_and_corner_only() {
        let v = view((100, 100, 260, 280));
        assert_eq!(resize_edges(&v, (255, 150)), (true, false));
        assert_eq!(resize_edges(&v, (150, 275)), (false, true));
        assert_eq!(resize_edges(&v, (255, 275)), (true, true));
        assert_eq!(resize_edges(&v, (150, 150)), (false, false)); // title/body: drag or click
        assert_eq!(resize_edges(&v, (262, 150)), (true, false)); // just outside still grabs
        assert_eq!(resize_edges(&v, (400, 150)), (false, false));
    }
}
