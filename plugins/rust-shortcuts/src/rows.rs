//! The row picked with the keyboard: moving it, keeping it in view, finding it in the window.
use crate::state::*;
use winrust_common::shortcuts::{self as sc, Action};

/// Picks the row `by` rows away from the picked one (`i32::MIN` and `i32::MAX`: the first and the last), or the first row in
/// view when none is picked, and scrolls it into the list, `page` tall. The first row brings the header above it.
pub(crate) fn pick_row(a: &mut App, by: i32, page: i32) {
    let (mut rows, mut y) = (vec![], 0);
    for it in visible_items(a) {
        if let Item::Action(act) = it {
            rows.push((act, y));
        }
        y += item_height(&it);
    }
    let Some(last) = rows.len().checked_sub(1) else { return };
    let to = match rows.iter().position(|r| Some(r.0) == a.row) {
        Some(i) => i.saturating_add_signed(by as isize).min(last),
        None if by == i32::MIN => 0,
        None if by == i32::MAX => last,
        None => rows.iter().position(|r| r.1 >= a.scroll).unwrap_or(last),
    };
    let (act, top) = rows[to];
    a.row = Some(act);
    let highest = if to == 0 { 0 } else { top };
    a.scroll = a.scroll.clamp((top + ROW_H - page).min(highest), highest);
}

/// Every conflicting pair on this machine (all of them while uninstalled tools are shown, so the
/// overview agrees with the red rows either way).
pub(crate) fn conflict_pairs(a: &App) -> Vec<(Action, Action)> {
    sc::conflicts(&a.table, |tool| a.show_all || a.installed[tool_idx(tool)])
}

/// Picks the next row that takes part in a conflict (after the picked one, wrapping around) and
/// scrolls it into view, clearing whatever hid it (search, another tool's page, uninstalled tools).
/// false: there is no conflict to jump to.
pub(crate) fn jump_to_conflict(a: &mut App, page: i32) -> bool {
    let mut targets: Vec<Action> = vec![];
    for (x, y) in conflict_pairs(a) {
        for act in [x, y] {
            if !targets.contains(&act) {
                targets.push(act);
            }
        }
    }
    if targets.is_empty() {
        return false;
    }
    let next = a.row.and_then(|r| targets.iter().position(|&t| t == r)).map_or(0, |i| (i + 1) % targets.len());
    let act = targets[next];
    a.query.clear();
    if a.nav.is_some_and(|t| t != act.tool()) {
        a.nav = Some(act.tool());
    }
    if !a.installed[tool_idx(act.tool())] {
        a.show_all = true;
    }
    a.row = Some(act);
    let (mut y, mut top) = (0, 0);
    for it in visible_items(a) {
        if matches!(it, Item::Action(x) if x == act) {
            top = y;
        }
        y += item_height(&it);
    }
    a.scroll = a.scroll.clamp((top + ROW_H - page).min(top), top);
    true
}

/// The top of `act`'s row in the window. None: it is not listed.
pub(crate) fn row_top(a: &App, act: Action) -> Option<i32> {
    let mut y = HEAD_H + 8 - a.scroll;
    visible_items(a).iter().find_map(|it| {
        let top = y;
        y += item_height(it);
        matches!(it, Item::Action(x) if *x == act).then_some(top)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use winrust_common::shortcuts::TOOLS;

    #[test]
    fn the_keyboard_walks_over_the_headers_and_keeps_the_row_in_view() {
        let mut a = App { installed: [true; TOOLS.len()], ..App::default() };
        let page = 3 * ROW_H;
        let count = sc::ALL.len();
        pick_row(&mut a, 1, page);
        let first = a.row.unwrap();
        assert_eq!((a.scroll, row_top(&a, first)), (0, Some(HEAD_H + 8 + GROUP_H)), "the first press picks the first row");
        let mut seen = vec![first];
        for _ in 1..count {
            pick_row(&mut a, 1, page);
            let top = row_top(&a, a.row.unwrap()).unwrap() - HEAD_H - 8;
            assert!(top >= 0 && top + ROW_H <= page, "{top}");
            seen.push(a.row.unwrap());
        }
        seen.dedup();
        assert_eq!(seen.len(), count, "each row once");
        pick_row(&mut a, 1, page);
        assert_eq!(a.row, seen.last().copied(), "it stops at the end");
        pick_row(&mut a, i32::MIN, page);
        assert_eq!((a.row, a.scroll), (Some(first), 0));

        a.row = None;
        a.scroll = GROUP_H + ROW_H; // the wheel went one row down
        pick_row(&mut a, -1, page);
        assert_eq!((a.row, a.scroll), (Some(seen[1]), GROUP_H + ROW_H), "the first row in view");
        a.query = "no such shortcut".into();
        pick_row(&mut a, 1, page);
        assert!(row_top(&a, seen[1]).is_none());
    }

    #[test]
    fn the_conflict_chip_jumps_from_one_conflicting_row_to_the_next() {
        let mut a = App { installed: [true; TOOLS.len()], ..App::default() };
        let page = 3 * ROW_H;
        assert!(!jump_to_conflict(&mut a, page), "no conflicts by default");
        a.table[Action::TaskmgrToggle as usize] = Action::BarTile.default();
        a.query = "no such shortcut".into(); // hidden by the search: the jump clears it
        assert!(jump_to_conflict(&mut a, page));
        assert_eq!(a.row, Some(Action::BarTile));
        assert!(a.query.is_empty());
        let top = row_top(&a, Action::BarTile).unwrap() - HEAD_H - 8;
        assert!(top >= 0 && top + ROW_H <= page, "{top}");
        assert!(jump_to_conflict(&mut a, page));
        assert_eq!(a.row, Some(Action::TaskmgrToggle));
        assert!(jump_to_conflict(&mut a, page));
        assert_eq!(a.row, Some(Action::BarTile), "it wraps around");
    }
}
