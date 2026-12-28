//! Smart-group desktop layout: classify, lay boxes out, remember rects for the painter.
use super::*;

/// Smart grouping: classify every icon, lay the boxes out, remember box rects for
/// the painter. Failure-isolated: any surprise falls back to leaving icons put.
pub(super) fn layout_grouped(list: HWND, names: &[String]) {
    use crate::desktop::groups;
    let cfg = groups::load_cfg();
    let defs = groups::all_defs(&cfg);
    let dirs: Vec<bool> = ST.with_borrow(|st| st.rows.iter().map(|r| r.dir).collect());
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); defs.len()];
    for (i, name) in names.iter().enumerate() {
        let g = groups::classify(name, dirs.get(i).copied().unwrap_or(false), &defs, &cfg.manual);
        members[g].push(i);
    }
    let g = Grid::of(list);
    let (cols, rows) = g.cells.iter().fold((0, 0), |(c, r), &(x, y)| (c.max(x + 1), r.max(y + 1)));
    let counts: Vec<usize> = members.iter().map(Vec::len).collect();
    let collapsed: Vec<bool> = defs.iter().map(|d| d.collapsed).collect();
    let plans = groups::plan_boxes(&counts, &collapsed, cols, rows);
    let o = origin();
    let mut boxes = Vec::new();
    for plan in &plans {
        // a dragged box keeps its saved grid position (clamped on screen); others flow
        let (col, row) = cfg.pos.get(&defs[plan.group].name)
            .map(|&(c, r)| groups::clamp_pos(c, r, plan.cols, plan.rows, cols, rows))
            .unwrap_or((plan.col, plan.row));
        let (dx, dy) = (col - plan.col, row - plan.row);
        for (k, &i) in members[plan.group].iter().enumerate() {
            set_pos(list, i, g.at((plan.cells[k].0 + dx, plan.cells[k].1 + dy)));
        }
        let (x, y) = (o.0 + col * g.cx, o.1 + row * g.cy);
        boxes.push((defs[plan.group].name.clone(), (x, y, x + plan.cols * g.cx, y + plan.rows * g.cy), defs[plan.group].collapsed, counts[plan.group], y + g.cy));
    }
    GROUP_BOXES.with_borrow_mut(|b| *b = boxes);
}

/// The group box under a list-coords point, for drag-into-group and title clicks.
pub(crate) fn group_at(pt: (i32, i32)) -> Option<String> {
    GROUP_BOXES.with_borrow(|b| b.iter().find(|(_, (l, t, r, bot), _, _, _)| pt.0 >= *l && pt.0 < *r && pt.1 >= *t && pt.1 < *bot).map(|(n, ..)| n.clone()))
}


thread_local! {
    /// A box drag by its title row: (group, press point, box col/row then, cell w/h,
    /// box cols/rows, grid cols/rows). Icons are never grabbed this way: the caller
    /// only starts it where no icon is hit.
    static BOX_DRAG: RefCell<Option<(String, (i32, i32), (i32, i32), (i32, i32), (i32, i32), (i32, i32))>> = const { RefCell::new(None) };
}

/// Press on a box title row starts dragging the whole box. True when grabbed.
pub(crate) fn box_drag_begin(list: HWND, pt: (i32, i32)) -> bool {
    if !crate::desktop::groups::groups_enabled() { return false; }
    let hit = GROUP_BOXES.with_borrow(|b| b.iter()
        .find(|(_, (l, t, r, _), _, _, title_bot)| pt.0 >= *l && pt.0 < *r && pt.1 >= *t && pt.1 < *title_bot)
        .map(|(n, rect, ..)| (n.clone(), *rect)));
    let Some((name, (l, t, r, bot))) = hit else { return false };
    let g = Grid::of(list);
    let (cols, rows) = g.cells.iter().fold((0, 0), |(c, r), &(x, y)| (c.max(x + 1), r.max(y + 1)));
    let o = origin();
    let col = (l - o.0).div_euclid(g.cx.max(1));
    let row = (t - o.1).div_euclid(g.cy.max(1));
    let box_cols = ((r - l) / g.cx.max(1)).max(1);
    let box_rows = ((bot - t) / g.cy.max(1)).max(1);
    BOX_DRAG.with_borrow_mut(|d| *d = Some((name, pt, (col, row), (g.cx, g.cy), (box_cols, box_rows), (cols, rows))));
    true
}

pub(crate) fn box_dragging() -> bool { BOX_DRAG.with_borrow(|d| d.is_some()) }

/// Move the dragged box by whole cells; the position is saved as it changes so a
/// restart keeps it, and clamped so the box never leaves the screen.
pub(crate) fn box_drag_move(list: HWND, pt: (i32, i32)) {
    let Some((name, start, orig, cell, size, grid)) = BOX_DRAG.with_borrow(|d| d.clone()) else { return };
    let dc = ((pt.0 - start.0) as f32 / cell.0.max(1) as f32).round() as i32;
    let dr = ((pt.1 - start.1) as f32 / cell.1.max(1) as f32).round() as i32;
    let want = crate::desktop::groups::clamp_pos(orig.0 + dc, orig.1 + dr, size.0, size.1, grid.0, grid.1);
    let mut cfg = crate::desktop::groups::load_cfg();
    if cfg.pos.get(&name) == Some(&want) { return; }
    cfg.pos.insert(name, want);
    crate::desktop::groups::save_cfg(&cfg);
    relayout(list);
}

pub(crate) fn box_drag_end() -> bool { BOX_DRAG.with_borrow_mut(|d| d.take().is_some()) }

/// Esc during a box drag puts the box back where it was grabbed.
pub(crate) fn box_drag_cancel(list: HWND) -> bool {
    let Some((name, _, orig, ..)) = BOX_DRAG.with_borrow_mut(|d| d.take()) else { return false };
    let mut cfg = crate::desktop::groups::load_cfg();
    cfg.pos.insert(name, orig);
    crate::desktop::groups::save_cfg(&cfg);
    relayout(list);
    true
}
