//! Desktop widget host: where the widgets (clock, monitor, weather, to-dos,
//! note, countdown) sit on the icon grid, and dragging / resizing / folding
//! them. Same layer and glass as the smart-group boxes, but independent of
//! grouping: laid out on every desktop layout, grouping on or off. Placement
//! is saved in `desktop-groups.txt` (`widget` lines, see desktop::widgets).

use super::*;
use crate::desktop::widgets::{self, Kind, WidgetDef};

/// One widget on screen, for the painter and hit-testing.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WidgetView {
    pub kind: Kind,
    pub rect: (i32, i32, i32, i32),
    pub title_bot: i32,
    pub collapsed: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum DragMode { Move, Resize { right: bool, bottom: bool } }

struct Drag {
    kind: Kind,
    mode: DragMode,
    start: (i32, i32),
    orig: WidgetDef,
    cell: (i32, i32),
    grid: (i32, i32),
}

thread_local! {
    pub(crate) static WIDGET_VIEWS: RefCell<Vec<WidgetView>> = const { RefCell::new(Vec::new()) };
    static LAID: RefCell<Vec<WidgetDef>> = const { RefCell::new(Vec::new()) };
    static DRAG: RefCell<Option<Drag>> = const { RefCell::new(None) };
}

/// True when the saved widget set differs from what is laid out (menu pick,
/// hand-edited file, another instance): the 2 s tick relayouts then.
pub(crate) fn widgets_stale(defs: &[WidgetDef]) -> bool { LAID.with_borrow(|l| l.as_slice() != defs) }

/// Lay the widgets out on the icon grid and prime their data lines.
pub(crate) fn layout_widgets(list: HWND) {
    let cfg = crate::desktop::groups::load_cfg();
    let g = Grid::of(list);
    let (cols, rows) = g.cells.iter().fold((0, 0), |(c, r), &(x, y)| (c.max(x + 1), r.max(y + 1)));
    let (cols, rows) = (cols.max(4), rows.max(3));
    let o = origin();
    let views = cfg.widgets.iter().map(|w| {
        let w = widgets::clamp_def(*w, cols, rows);
        let (x, y) = (o.0 + w.col * g.cx, o.1 + w.row * g.cy);
        WidgetView {
            kind: w.kind,
            rect: (x, y, x + w.cols * g.cx, y + w.shown_rows() * g.cy),
            title_bot: y + g.cy,
            collapsed: w.collapsed,
        }
    }).collect();
    WIDGET_VIEWS.with_borrow_mut(|v| *v = views);
    LAID.with_borrow_mut(|l| *l = cfg.widgets.clone());
    crate::desktop::widget_data::refresh(&cfg.widgets);
}

fn view_at(pt: (i32, i32)) -> Option<WidgetView> {
    WIDGET_VIEWS.with_borrow(|v| v.iter().rev()
        .find(|w| pt.0 >= w.rect.0 && pt.0 < w.rect.2 && pt.1 >= w.rect.1 && pt.1 < w.rect.3).copied())
}

/// The fold chevron's zone: the title row's right end.
fn on_chevron(view: &WidgetView, pt: (i32, i32)) -> bool {
    pt.1 < view.title_bot && pt.0 >= view.rect.2 - crate::ui::sc(40)
}

/// On a resize edge (right or bottom strip, unfolded only).
fn on_edge(view: &WidgetView, pt: (i32, i32)) -> bool {
    !view.collapsed && (pt.0 >= view.rect.2 - crate::ui::sc(12) || pt.1 >= view.rect.3 - crate::ui::sc(12))
}

fn save_and_layout(list: HWND, cfg: &crate::desktop::groups::GroupsCfg) {
    crate::desktop::groups::save_cfg(cfg);
    layout_widgets(list);
    unsafe { desk_alpha::request_render(list) };
}

/// Left click inside a widget: the chevron folds/unfolds, the body takes the
/// click (no marquee through a widget); the title row otherwise falls through
/// to dragging, like a group box. True = taken.
pub(crate) fn widget_click(list: HWND, pt: (i32, i32)) -> bool {
    let Some(view) = view_at(pt) else { return false };
    if on_chevron(&view, pt) {
        let mut cfg = crate::desktop::groups::load_cfg();
        if let Some(w) = cfg.widgets.iter_mut().find(|w| w.kind == view.kind) { w.collapsed = !w.collapsed; }
        save_and_layout(list, &cfg);
        return true;
    }
    if on_edge(&view, pt) { return false; } // resize edge: drag territory
    if pt.1 < view.title_bot { return false; } // title: drag territory
    true
}

/// Double click: file-backed widgets open their data file; the rest just take it.
pub(crate) fn widget_dblclick(_list: HWND, pt: (i32, i32)) -> bool {
    let Some(view) = view_at(pt) else { return false };
    if !on_chevron(&view, pt) { widgets::open_data_file(view.kind); }
    true
}

/// Press on a widget title row drags it; press on its right/bottom edge
/// resizes it (whole cells). True when grabbed.
pub(crate) fn widget_drag_begin(list: HWND, pt: (i32, i32)) -> bool {
    let Some(view) = view_at(pt) else { return false };
    let mode = if on_chevron(&view, pt) { return false } else if on_edge(&view, pt) {
        DragMode::Resize { right: pt.0 >= view.rect.2 - crate::ui::sc(12), bottom: pt.1 >= view.rect.3 - crate::ui::sc(12) }
    }
        else if pt.1 < view.title_bot && !on_chevron(&view, pt) { DragMode::Move }
        else { return false };
    let cfg = crate::desktop::groups::load_cfg();
    let Some(orig) = cfg.widgets.iter().find(|w| w.kind == view.kind).copied() else { return false };
    let g = Grid::of(list);
    let (cols, rows) = g.cells.iter().fold((0, 0), |(c, r), &(x, y)| (c.max(x + 1), r.max(y + 1)));
    DRAG.with_borrow_mut(|d| *d = Some(Drag {
        kind: view.kind, mode, start: pt, orig, cell: (g.cx, g.cy), grid: (cols.max(4), rows.max(3)),
    }));
    true
}

pub(crate) fn widget_dragging() -> bool { DRAG.with_borrow(|d| d.is_some()) }

/// A press where no icon is hit: widgets first (they paint over group boxes),
/// then the group boxes. True = taken (focus/capture set as needed).
pub(crate) fn widget_or_box_press(list: HWND, pt: (i32, i32)) -> bool {
    if widget_click(list, pt) { unsafe { SetFocus(list) }; return true; }
    if widget_drag_begin(list, pt) { unsafe { SetFocus(list); SetCapture(list) }; return true; }
    if !widget_at(pt) && super::box_press(list, pt) { unsafe { SetFocus(list) }; if super::box_captured() { unsafe { SetCapture(list) }; } return true; }
    false
}

fn widget_at(pt: (i32, i32)) -> bool { view_at(pt).is_some() }

/// Pointer move during a widget or box drag. True = taken.
pub(crate) fn widget_or_box_drag_move(list: HWND, pt: (i32, i32)) -> bool {
    if widget_dragging() { widget_drag_move(list, pt); true }
    else { super::box_pointer_move(list, pt) }
}

/// Move/resize by whole cells; saved as it changes, clamped to the grid.
pub(crate) fn widget_drag_move(list: HWND, pt: (i32, i32)) {
    let Some((kind, mode, start, orig, cell, grid)) = DRAG.with_borrow(|d| {
        d.as_ref().map(|d| (d.kind, d.mode, d.start, d.orig, d.cell, d.grid))
    }) else { return };
    let dc = ((pt.0 - start.0) as f32 / cell.0.max(1) as f32).round() as i32;
    let dr = ((pt.1 - start.1) as f32 / cell.1.max(1) as f32).round() as i32;
    let want = match mode {
        DragMode::Move => widgets::clamp_def(WidgetDef { col: orig.col + dc, row: orig.row + dr, ..orig }, grid.0, grid.1),
        DragMode::Resize { right, bottom } => {
            // only the grabbed edge(s) follow the pointer (corner: both),
            // each clamped to 2..=6 cells and to the grid
            let cols = if right { (orig.cols + dc).clamp(2, 6).min((grid.0 - orig.col).max(2)) } else { orig.cols };
            let rows = if bottom { (orig.rows + dr).clamp(2, 6).min((grid.1 - orig.row).max(2)) } else { orig.rows };
            WidgetDef { cols, rows, ..orig }
        }
    };
    let mut cfg = crate::desktop::groups::load_cfg();
    let Some(slot) = cfg.widgets.iter_mut().find(|w| w.kind == kind) else { return };
    if *slot == want { return; }
    *slot = want;
    save_and_layout(list, &cfg);
}

pub(crate) fn widget_drag_end() -> bool { DRAG.with_borrow_mut(|d| d.take().is_some()) }

/// Esc during a widget drag puts it back where it was grabbed.
pub(crate) fn widget_drag_cancel(list: HWND) -> bool {
    let Some(drag) = DRAG.with_borrow_mut(|d| d.take()) else { return false };
    let mut cfg = crate::desktop::groups::load_cfg();
    if let Some(slot) = cfg.widgets.iter_mut().find(|w| w.kind == drag.kind) { *slot = drag.orig; }
    save_and_layout(list, &cfg);
    true
}
