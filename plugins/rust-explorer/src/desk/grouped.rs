//! Smart-group desktop layout: classify, lay boxes out, remember rects for the painter.
//! A box is a unit: one group, one mapped real folder, or several merged into
//! tabs (only the active tab's icons/items show; the rest are parked offscreen
//! or simply not painted — original files and icon positions are untouched).
use super::*;
use crate::desktop::folderbox::{self, Member};
use std::collections::HashMap;

/// One tab pill in a merged box's title row.
#[derive(Clone, Debug)]
pub(crate) struct BoxTab { pub key: String, pub name: String, pub count: usize, pub rect: (i32, i32, i32, i32), pub active: bool, pub folder: Option<PathBuf>, pub group: Option<String> }

/// One painted item of a mapped-folder box (the real file, in place).
#[derive(Clone, Debug)]
pub(crate) struct BoxItem { pub path: PathBuf, pub name: String, pub rect: (i32, i32, i32, i32), pub sys_idx: i32 }

/// Everything the painter and hit-testing need about one box on screen.
#[derive(Clone, Debug)]
pub(crate) struct BoxView {
    pub key: String,
    pub title: String,
    pub rect: (i32, i32, i32, i32),
    pub title_bot: i32,
    pub collapsed: bool,
    pub tabs: Vec<BoxTab>,
    pub items: Vec<BoxItem>,
    pub folder: Option<PathBuf>, // active tab is a mapped folder
    pub group: Option<String>,   // active tab is a smart group
    pub total: usize,            // active tab's real item count (items are the scroll window)
    pub partition: Option<String>, // active tab is a named partition
    pub peeked: bool,            // collapsed in cfg but hover-peeked open
    pub col: i32, pub row: i32, pub cols: i32, pub rows: i32, // box place and size in grid cells
    pub cell: (i32, i32),        // grid cell w/h in px
    pub bounds: (i32, i32, i32, i32), // real grid bounds across monitors (min col/row, max col/row)
    pub scroll: i32, pub max_scroll: i32, // wheel scroll offset / maximum, in rows
}

thread_local! {
    pub(crate) static BOX_VIEWS: RefCell<Vec<BoxView>> = const { RefCell::new(Vec::new()) };
    static ICON_CACHE: RefCell<HashMap<PathBuf, i32>> = RefCell::new(HashMap::new());
}

fn icon_cached(path: &Path, is_dir: bool) -> i32 {
    if let Some(i) = ICON_CACHE.with_borrow(|c| c.get(path).copied()) { return i; }
    let idx = crate::icon_of(&path.to_path_buf(), is_dir);
    ICON_CACHE.with_borrow_mut(|c| {
        if c.len() > 512 { c.clear(); }
        c.insert(path.to_path_buf(), idx);
    });
    idx
}

/// Tab pill rects across the title row, shrinking to fit the box width. Pure.
fn tab_rects(names: &[String], x: i32, y: i32, w: i32, h: i32, sc: impl Fn(i32) -> i32) -> Vec<(i32, i32, i32, i32)> {
    if names.is_empty() { return Vec::new(); }
    let gap = sc(6);
    let avail = (w - sc(20)).max(0);
    let want: Vec<i32> = names.iter().map(|n| (sc(34) + n.chars().count() as i32 * sc(8)).clamp(sc(56), sc(160))).collect();
    let total: i32 = want.iter().sum::<i32>() + gap * (names.len() as i32 - 1);
    let scale = if total > avail && total > 0 { avail as f32 / total as f32 } else { 1.0 };
    let mut out = Vec::new();
    let mut cx = x + sc(10);
    for wd in want {
        let wd = ((wd as f32 * scale) as i32).max(sc(36));
        out.push((cx, y + sc(6), cx + wd, y + h - sc(10)));
        cx += wd + gap;
    }
    out
}

/// Smart grouping: classify every icon, lay the boxes out, remember box rects for
/// the painter. Failure-isolated: any surprise falls back to leaving icons put.
pub(super) fn layout_grouped(list: HWND, names: &[String]) {
    use crate::desktop::groups;
    let cfg = groups::load_cfg();
    let defs = groups::all_defs(&cfg);
    let dirs: Vec<bool> = ST.with_borrow(|st| st.rows.iter().map(|r| r.dir).collect());
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); defs.len()];
    let mut loose_icons: Vec<usize> = Vec::new();
    for (i, name) in names.iter().enumerate() {
        if crate::desktop::partition::is_loose(&cfg, name) { loose_icons.push(i); continue; }
        let g = groups::classify(name, dirs.get(i).copied().unwrap_or(false), &defs, &cfg.manual);
        members[g].push(i);
    }
    let units = folderbox::units(&cfg, &defs);
    // per unit: active member, its shown count, real total, folder entries
    struct UnitPlan { active: Member, shown: usize, total: usize, entries: Vec<folderbox::Entry>, collapsed: bool, force: bool, size: Option<(i32, i32)>, peeked: bool }
    let mut uplans: Vec<UnitPlan> = Vec::new();
    for unit in &units {
        let active = folderbox::active_member(&cfg, &defs, unit);
        let (shown, total, entries) = match active {
            Member::Group(i) => (members[i].len(), members[i].len(), Vec::new()),
            Member::Folder(i) => {
                let (entries, total) = folderbox::entries(Path::new(&cfg.folders[i].path));
                (entries.len(), total, entries)
            }
        };
        // an empty partition/folder/merged box still shows (drop target); an empty lone group stays hidden as before
        let force = unit.len() > 1 || matches!(active, Member::Folder(_)) || matches!(active, Member::Group(i) if defs[i].partition);
        let unit_key = folderbox::unit_key(&cfg, &defs, unit);
        let peeked = super::boxctl::peek_key().as_deref() == Some(unit_key.as_str());
        let collapsed = !peeked && cfg.collapsed.iter().any(|c| c == &folderbox::member_key(&cfg, &defs, active) || c == &unit_key);
        let size = cfg.sizes.get(&folderbox::unit_key(&cfg, &defs, unit)).or_else(|| cfg.sizes.get(&folderbox::member_name(&cfg, &defs, active))).copied();
        uplans.push(UnitPlan { active, shown, total, entries, collapsed, force, size, peeked });
    }
    let g = Grid::of(list);
    let bounds = g.cells.iter().fold((0, 0, 0, 0), |(a, b, c, d), &(x, y)| (a.min(x), b.min(y), c.max(x), d.max(y)));
    let (cols, rows) = (bounds.2 + 1, bounds.3 + 1);
    let counts: Vec<usize> = uplans.iter().map(|u| u.shown).collect();
    let collapsed: Vec<bool> = uplans.iter().map(|u| u.collapsed).collect();
    let force: Vec<bool> = uplans.iter().map(|u| u.force).collect();
    let sizes: Vec<Option<(i32, i32)>> = uplans.iter().map(|u| u.size).collect();
    let plans = crate::desktop::partition::plan(&counts, &collapsed, &force, &sizes, cols, rows);
    let o = origin();
    let mut boxes = Vec::new();
    let mut views = Vec::new();
    // icons of inactive tabs and collapsed boxes park offscreen (never saved over the user's layout)
    let mut placed = vec![false; names.len()];
    for plan in &plans {
        let unit = &units[plan.group];
        let up = &uplans[plan.group];
        let key = folderbox::unit_key(&cfg, &defs, unit);
        let (col, row) = cfg.pos.get(&key).or_else(|| cfg.pos.get(&folderbox::member_name(&cfg, &defs, up.active)))
            .map(|&(c, r)| crate::desktop::partition::clamp_in_bounds(c, r, plan.cols, plan.rows, bounds))
            .unwrap_or((plan.col, plan.row));
        let (scroll, max_scroll) = if up.collapsed { (0, 0) } else { super::boxctl::scroll_offset(&key, up.shown, plan.cols, plan.rows) };
        let (x, y) = (o.0 + col * g.cx, o.1 + row * g.cy);
        let rect = (x, y, x + plan.cols * g.cx, y + plan.rows * g.cy);
        // only the scroll window of members is placed; the rest park offscreen
        let window = |k: usize| -> Option<(i32, i32)> {
            let row_in = (k as i32) / plan.cols.max(1) - scroll;
            (0..(plan.rows - 1).max(0)).contains(&row_in).then_some((col + (k as i32) % plan.cols.max(1), row + 1 + row_in))
        };
        if !up.collapsed {
            if let Member::Group(gi) = up.active {
                for (k, &i) in members[gi].iter().enumerate() {
                    if let Some(cell) = window(k) {
                        set_pos(list, i, g.at(cell));
                        placed[i] = true;
                    }
                }
            }
        }
        let items: Vec<BoxItem> = if up.collapsed { Vec::new() } else {
            up.entries.iter().enumerate().filter_map(|(k, e)| {
                let cell = window(k)?;
                let (ix, iy) = (o.0 + cell.0 * g.cx, o.1 + cell.1 * g.cy);
                Some(BoxItem { path: e.path.clone(), name: crate::shown_name(&e.name, true), rect: (ix, iy, ix + g.cx, iy + g.cy), sys_idx: icon_cached(&e.path, e.is_dir) })
            }).collect()
        };
        let tab_names: Vec<String> = if unit.len() > 1 { unit.iter().map(|&m| folderbox::member_name(&cfg, &defs, m)).collect() } else { Vec::new() };
        let rects = tab_rects(&tab_names, rect.0, rect.1, rect.2 - rect.0, g.cy, crate::ui::sc);
        let tabs: Vec<BoxTab> = unit.iter().zip(rects).map(|(&m, r)| BoxTab {
            key: folderbox::member_key(&cfg, &defs, m),
            name: folderbox::member_name(&cfg, &defs, m),
            count: match m { Member::Group(i) => members[i].len(), Member::Folder(i) => folderbox::entries(Path::new(&cfg.folders[i].path)).1 },
            rect: r,
            active: m == up.active,
            folder: match m { Member::Folder(i) => Some(PathBuf::from(&cfg.folders[i].path)), Member::Group(_) => None },
            group: match m { Member::Group(i) => Some(defs[i].name.clone()), Member::Folder(_) => None },
        }).collect();
        let (folder, group) = match up.active {
            Member::Folder(i) => (Some(PathBuf::from(&cfg.folders[i].path)), None),
            Member::Group(i) => (None, Some(defs[i].name.clone())),
        };
        let title = folderbox::member_name(&cfg, &defs, up.active);
        let partition = match up.active { Member::Group(i) if defs[i].partition => Some(defs[i].name.clone()), _ => None };
        boxes.push((key.clone(), rect, up.collapsed, up.total, y + g.cy));
        views.push(BoxView { key, title, rect, title_bot: y + g.cy, collapsed: up.collapsed, tabs, items, folder, group, total: up.total,
            partition, peeked: up.peeked, col, row, cols: plan.cols, rows: plan.rows, cell: (g.cx, g.cy), bounds, scroll, max_scroll });
    }
    // scattered icons sit at their own cell, snapped to a real monitor cell
    // (never a dead zone between monitors), never on top of each other
    let mut loose_taken: std::collections::HashSet<(i32, i32)> = std::collections::HashSet::new();
    for &i in &loose_icons {
        let want = cfg.loose.get(&names[i].to_lowercase()).copied().unwrap_or((0, 0));
        let cell = if g.cell(g.at(want)) == Some(want) && !loose_taken.contains(&want) { want } else { g.free(&loose_taken, Some(want)) };
        loose_taken.insert(cell);
        set_pos(list, i, g.at(cell));
        placed[i] = true;
    }
    for (i, &done) in placed.iter().enumerate() {
        if !done { set_pos(list, i, (-100_000, -100_000)); }
    }
    // pre-warm folder-item icons here, never inside the painter's surface borrow
    let icon_px = crate::ui::sc(crate::desk_metrics::desktop_metrics(crate::desktop_scale()).0).max(1);
    for v in &views { for i in &v.items { unsafe { let _ = crate::desk_icons::ensure_cached(i.sys_idx, icon_px); } } }
    GROUP_BOXES.with_borrow_mut(|b| *b = boxes);
    BOX_VIEWS.with_borrow_mut(|b| *b = views);
}

thread_local! {
    /// A box drag by its title row: (key, press point, box col/row then, cell w/h,
    /// box cols/rows, grid bounds, moved-by-a-cell). Icons are never grabbed this
    /// way: the caller only starts it where no icon is hit.
    static BOX_DRAG: RefCell<Option<(String, (i32, i32), (i32, i32), (i32, i32), (i32, i32), (i32, i32, i32, i32), bool)>> = const { RefCell::new(None) };
}

/// Press on a box title row starts dragging the whole box. True when grabbed.
pub(crate) fn box_drag_begin(list: HWND, pt: (i32, i32)) -> bool {
    if !crate::desktop::groups::groups_active() { return false; }
    let hit = GROUP_BOXES.with_borrow(|b| b.iter()
        .find(|(_, (l, t, r, _), _, _, title_bot)| pt.0 >= *l && pt.0 < *r && pt.1 >= *t && pt.1 < *title_bot)
        .map(|(n, rect, ..)| (n.clone(), *rect)));
    let Some((name, (l, t, r, bot))) = hit else { return false };
    let g = Grid::of(list);
    let bounds = g.cells.iter().fold((0, 0, 0, 0), |(a, b, c, d), &(x, y)| (a.min(x), b.min(y), c.max(x), d.max(y)));
    let o = origin();
    let col = (l - o.0).div_euclid(g.cx.max(1));
    let row = (t - o.1).div_euclid(g.cy.max(1));
    let box_cols = ((r - l) / g.cx.max(1)).max(1);
    let box_rows = ((bot - t) / g.cy.max(1)).max(1);
    BOX_DRAG.with_borrow_mut(|d| *d = Some((name, pt, (col, row), (g.cx, g.cy), (box_cols, box_rows), bounds, false)));
    true
}

pub(crate) fn box_dragging() -> bool { BOX_DRAG.with_borrow(|d| d.is_some()) }

/// Move the dragged box by whole cells; the position is saved as it changes so a
/// restart keeps it, and clamped so the box never leaves the screen.
pub(crate) fn box_drag_move(list: HWND, pt: (i32, i32)) {
    let Some((name, start, orig, cell, size, bounds, _)) = BOX_DRAG.with_borrow(|d| d.clone()) else { return };
    let dc = ((pt.0 - start.0) as f32 / cell.0.max(1) as f32).round() as i32;
    let dr = ((pt.1 - start.1) as f32 / cell.1.max(1) as f32).round() as i32;
    let want = crate::desktop::partition::clamp_in_bounds(orig.0 + dc, orig.1 + dr, size.0, size.1, bounds);
    if want != orig { BOX_DRAG.with_borrow_mut(|d| if let Some(d) = d { d.6 = true; }); }
    let mut cfg = crate::desktop::groups::load_cfg();
    if cfg.pos.get(&name) == Some(&want) { return; }
    cfg.pos.insert(name, want);
    crate::desktop::groups::save_cfg(&cfg);
    relayout(list);
}

/// Collapse or expand one box by its unit key (the active member's own
/// collapsed entry, from the View menu, is cleared along the way).
pub(crate) fn toggle_collapsed(list: HWND, key: &str) {
    let member = BOX_VIEWS.with_borrow(|b| b.iter().find(|v| v.key == key).and_then(|v| {
        v.group.clone().or_else(|| v.folder.as_ref().map(|f| folderbox::folder_key(&f.to_string_lossy())))
    }));
    let mut cfg = crate::desktop::groups::load_cfg();
    if super::boxctl::peek_key().as_deref() == Some(key) {
        // clicking a peeked capsule pins it open for real
        cfg.collapsed.retain(|c| c != key && Some(c) != member.as_ref());
        crate::desktop::groups::save_cfg(&cfg);
        relayout(list);
        unsafe { desk_alpha::request_render(list) };
        return;
    }
    if cfg.collapsed.iter().any(|c| c == key || Some(c) == member.as_ref()) {
        cfg.collapsed.retain(|c| c != key && Some(c) != member.as_ref());
    } else {
        cfg.collapsed.push(key.into());
    }
    crate::desktop::groups::save_cfg(&cfg);
    relayout(list);
    unsafe { desk_alpha::request_render(list) };
}

/// Release after a title press: a press that never moved the box by a cell
/// and barely moved the pointer is a title click — collapse/expand.
pub(crate) fn box_drag_end(list: HWND, pt: Option<(i32, i32)>) -> bool {
    let Some((name, start, _, _, _, _, moved)) = BOX_DRAG.with_borrow_mut(|d| d.take()) else { return false };
    let still = pt.is_some_and(|p| (p.0 - start.0).abs() < crate::ui::sc(4).max(3) && (p.1 - start.1).abs() < crate::ui::sc(4).max(3));
    if !moved && still { toggle_collapsed(list, &name); }
    true
}

/// Esc during a box drag puts the box back where it was grabbed.
pub(crate) fn box_drag_cancel(list: HWND) -> bool {
    let Some((name, _, orig, ..)) = BOX_DRAG.with_borrow_mut(|d| d.take()) else { return false };
    let mut cfg = crate::desktop::groups::load_cfg();
    cfg.pos.insert(name, orig);
    crate::desktop::groups::save_cfg(&cfg);
    relayout(list);
    true
}

#[cfg(test)]
mod tests {
    use super::tab_rects;

    #[test]
    fn tab_pills_fit_and_shrink() {
        let names = vec!["Apps".to_string(), "Work folder".to_string(), "Pictures".to_string()];
        let rects = tab_rects(&names, 0, 0, 320, 98, |v| v);
        assert_eq!(rects.len(), 3);
        assert!(rects[0].0 < rects[1].0 && rects[1].0 < rects[2].0);
        assert!(rects[2].2 <= 320, "pills stay inside the box: {rects:?}");
        assert!(tab_rects(&[], 0, 0, 320, 98, |v| v).is_empty());
    }
}
