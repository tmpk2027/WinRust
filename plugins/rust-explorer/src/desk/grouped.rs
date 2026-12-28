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
        for (k, &i) in members[plan.group].iter().enumerate() {
            set_pos(list, i, g.at(plan.cells[k]));
        }
        let (x, y) = (o.0 + plan.col * g.cx, o.1 + plan.row * g.cy);
        boxes.push((defs[plan.group].name.clone(), (x, y, x + plan.cols * g.cx, y + plan.rows * g.cy), defs[plan.group].collapsed, counts[plan.group]));
    }
    GROUP_BOXES.with_borrow_mut(|b| *b = boxes);
}

/// The group box under a list-coords point, for drag-into-group and title clicks.
pub(crate) fn group_at(pt: (i32, i32)) -> Option<String> {
    GROUP_BOXES.with_borrow(|b| b.iter().find(|(_, (l, t, r, bot), _, _)| pt.0 >= *l && pt.0 < *r && pt.1 >= *t && pt.1 < *bot).map(|(n, ..)| n.clone()))
}

