//! Named desktop partitions (DeskBox-style, own code): an empty named box that
//! stays on the desktop and collects icons by manual assignment only — no
//! extension/keyword rules ever pull an icon into it, and a manual assignment
//! to it wins over every rule group. Partitions live in `desktop-groups.txt`
//! (`partition` lines; box sizes in `size`, scattered icons in `loose`, the
//! hide-all-boxes switch in `boxes-hidden` — unknown lines are ignored by
//! older builds). Pure config/layout logic here; menus in boxmenu.rs, pointer
//! handling in desk/boxctl.rs, drawing in desk_alpha/groups_draw.rs.

use super::groups::{BoxPlan, GroupDef, GroupsCfg};

/// `key|col|row` payload shared by the `pos` / `size` / `loose` lines. Pure.
pub(crate) fn parse_kcr(v: &str) -> Option<(String, i32, i32)> {
    let f: Vec<&str> = v.rsplitn(3, '|').collect();
    if f.len() != 3 { return None; }
    Some((f[2].trim().into(), f[1].trim().parse().ok()?, f[0].trim().parse().ok()?))
}

/// A partition name as stored: trimmed, separators flattened. None = unusable.
pub(crate) fn clean_name(s: &str) -> Option<String> {
    let s: String = s.chars().map(|c| if "|\t\r\n".contains(c) { ' ' } else { c }).collect();
    let s = s.trim().to_string();
    (!s.is_empty() && s.chars().count() <= 40 && !s.starts_with("folder:")).then_some(s)
}

/// True when `name` can be a new partition (or a rename target other than
/// `except`): no clash with a rule group, a built-in group or a partition,
/// because the name itself is the manual-assignment key. Pure.
pub(crate) fn name_ok(cfg: &GroupsCfg, defs: &[GroupDef], name: &str, except: Option<&str>) -> bool {
    clean_name(name).as_deref() == Some(name)
        && defs.iter().all(|d| Some(d.name.as_str()) == except || !d.name.eq_ignore_ascii_case(name))
        && cfg.partitions.iter().all(|p| Some(p.as_str()) == except || !p.eq_ignore_ascii_case(name))
}

/// First free default name ("New partition", "New partition 2", ...). Pure.
pub(crate) fn default_name(cfg: &GroupsCfg, defs: &[GroupDef], base: &str) -> String {
    if name_ok(cfg, defs, base, None) { return base.into(); }
    (2..100).map(|n| format!("{base} {n}")).find(|n| name_ok(cfg, defs, n, None)).unwrap_or_else(|| base.into())
}

fn rekey(map: &mut std::collections::HashMap<String, (i32, i32)>, old: &str, new: &str) {
    if let Some(v) = map.remove(old) { map.entry(new.into()).or_insert(v); }
}

/// Rename a partition (or rule group): every stored reference follows —
/// manual assignments, collapsed, dragged position, box size, tab merges and
/// the active tab — so nothing is orphaned under the old name. Pure over cfg.
pub(crate) fn rename_group(cfg: &mut GroupsCfg, old: &str, new: &str) -> bool {
    if old == new { return true; }
    let mut found = false;
    for p in &mut cfg.partitions { if p == old { *p = new.into(); found = true; } }
    for g in &mut cfg.custom { if g.name == old { g.name = new.into(); found = true; } }
    if !found { return false; }
    for v in cfg.manual.values_mut() { if v == old { *v = new.into(); } }
    for c in &mut cfg.collapsed { if c == old { *c = new.into(); } }
    rekey(&mut cfg.pos, old, new);
    rekey(&mut cfg.sizes, old, new);
    for keys in &mut cfg.merges { for k in keys { if k == old { *k = new.into(); } } }
    if let Some(v) = cfg.active_tab.remove(old) { cfg.active_tab.entry(new.into()).or_insert(v); }
    for v in cfg.active_tab.values_mut() { if v == old { *v = new.into(); } }
    true
}

/// Delete a partition (or rule group): icons assigned to it lose only the
/// assignment and fall back to their classified box; no file is touched and
/// no icon is scattered. Tab merges keep their remaining members. Pure.
pub(crate) fn delete_group(cfg: &mut GroupsCfg, name: &str) -> bool {
    let before = cfg.partitions.len() + cfg.custom.len();
    cfg.partitions.retain(|p| p != name);
    cfg.custom.retain(|g| g.name != name);
    if cfg.partitions.len() + cfg.custom.len() == before { return false; }
    cfg.manual.retain(|_, v| v != name);
    cfg.collapsed.retain(|c| c != name);
    cfg.pos.remove(name);
    cfg.sizes.remove(name);
    for keys in &mut cfg.merges { keys.retain(|k| k != name); }
    cfg.merges.retain(|keys| keys.len() >= 2);
    cfg.active_tab.remove(name);
    cfg.active_tab.retain(|_, v| v != name);
    true
}

/// An icon file was renamed: its manual assignment and scattered cell follow
/// the new name instead of dying with the old one. Pure over cfg.
pub(crate) fn rename_icon(cfg: &mut GroupsCfg, old: &str, new: &str) {
    let (old, new) = (old.to_lowercase(), new.to_lowercase());
    if old == new { return; }
    if let Some(v) = cfg.manual.remove(&old) { cfg.manual.entry(new.clone()).or_insert(v); }
    if let Some(v) = cfg.loose.remove(&old) { cfg.loose.entry(new).or_insert(v); }
}

/// Persisted form of rename_icon for finished renames (single, batch, undo):
/// the row name and the plain file name both follow, whichever was the key.
pub(crate) fn sync_icon_renames(pairs: &[(String, String)]) {
    if pairs.is_empty() { return; }
    let mut cfg = super::groups::load_cfg();
    if cfg.manual.is_empty() && cfg.loose.is_empty() { return; }
    for (old, new) in pairs {
        rename_icon(&mut cfg, old, new);
        let file = |n: &str| std::path::Path::new(n).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| n.into());
        rename_icon(&mut cfg, &file(old), &file(new));
    }
    super::groups::save_cfg(&cfg);
}

/// True when the icon is scattered loose on the desktop (dragged out of its
/// box): shown at its own cell, in no box. A manual assignment overrides a
/// stale loose cell. Pure.
pub(crate) fn is_loose(cfg: &GroupsCfg, name: &str) -> bool {
    let key = name.to_lowercase();
    !cfg.manual.contains_key(&key) && cfg.loose.contains_key(&key)
}

/// A box's stable 流光 hue: same box, same colour across restarts and
/// neighbours coming and going (identity colour, not position colour). Pure.
pub(crate) fn hue_of(key: &str) -> u32 {
    const HUES: [u32; 6] = [0x50C8FF, 0xFFBE3C, 0x5AE6A0, 0xC878FF, 0xFF6EA0, 0x64DCFF];
    let hash = key.bytes().fold(0x811c9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x01000193));
    HUES[(hash % HUES.len() as u32) as usize]
}

/// A box position/size kept inside the real grid bounds (which span every
/// monitor, so a box on a left-hand monitor keeps its negative columns
/// instead of being clamped onto the primary). Pure.
pub(crate) fn clamp_in_bounds(col: i32, row: i32, box_cols: i32, box_rows: i32, bounds: (i32, i32, i32, i32)) -> (i32, i32) {
    let (min_c, min_r, max_c, max_r) = bounds;
    (col.clamp(min_c, (max_c - box_cols + 1).max(min_c)), row.clamp(min_r, (max_r - box_rows + 1).max(min_r)))
}

/// Scroll window of a box: how many rows can scroll, and the offset clamped
/// into range. `rows` includes the title row. Pure.
pub(crate) fn scroll_range(total: usize, cols: i32, rows: i32, want: i32) -> (i32, i32) {
    let cols = cols.max(1);
    let content_rows = (total as i32 + cols - 1) / cols;
    let max = (content_rows - (rows - 1).max(0)).max(0);
    (want.clamp(0, max), max)
}

/// Lay boxes out like groups::plan_boxes, plus: `force` boxes show even when
/// empty (a partition, a mapped folder, a merged unit), a stored `size`
/// (cols, rows incl. title) wins over the automatic fit, and a box taller
/// than the grid is capped at the grid height so its overflow scrolls
/// instead of running off the screen. Cells cover every member (row-major
/// under the title); the caller windows them by the scroll offset. Pure.
pub(crate) fn plan(counts: &[usize], collapsed: &[bool], force: &[bool], sizes: &[Option<(i32, i32)>], grid_cols: i32, grid_rows: i32) -> Vec<BoxPlan> {
    let (grid_cols, grid_rows) = (grid_cols.max(4), grid_rows.max(3));
    let mut plans = Vec::new();
    let (mut x, mut y, mut band_h) = (0i32, 0i32, 0i32);
    for (group, &n) in counts.iter().enumerate() {
        if n == 0 && !force.get(group).copied().unwrap_or(false) { continue; }
        let is_collapsed = collapsed.get(group).copied().unwrap_or(false);
        let size = sizes.get(group).copied().flatten();
        let avail_rows = (grid_rows - 1).max(1);
        let auto_cols = ((n.max(1) as f32).sqrt().ceil() as i32).clamp(2, 5).max(((n as i32) + avail_rows - 1) / avail_rows);
        let cols = size.map_or(if is_collapsed { 2 } else { auto_cols }, |(c, _)| c.clamp(2, grid_cols)).min(grid_cols);
        let rows = if is_collapsed { 1 } else {
            size.map_or(1 + ((n.max(1) as i32) + cols - 1) / cols, |(_, r)| r.clamp(2, grid_rows)).min(grid_rows)
        };
        if x + cols > grid_cols && x > 0 {
            x = 0;
            y += band_h + 1;
            band_h = 0;
        }
        let cells = (0..n).map(|i| {
            if is_collapsed { (x, y) } else { (x + (i as i32) % cols, y + 1 + (i as i32) / cols) }
        }).collect();
        plans.push(BoxPlan { group, col: x, row: y, cols, rows, cells });
        x += cols + 1;
        band_h = band_h.max(rows);
    }
    plans
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::groups::all_defs;

    fn cfg() -> GroupsCfg {
        let mut cfg = GroupsCfg::default();
        cfg.partitions.push("Work".into());
        cfg.manual.insert("a.txt".into(), "Work".into());
        cfg.manual.insert("b.txt".into(), "Apps".into());
        cfg.collapsed.push("Work".into());
        cfg.pos.insert("Work".into(), (3, 2));
        cfg.sizes.insert("Work".into(), (4, 3));
        cfg.merges.push(vec!["Work".into(), "Apps".into()]);
        cfg.active_tab.insert("Work".into(), "Work".into());
        cfg.loose.insert("c.txt".into(), (7, 1));
        cfg
    }

    #[test]
    fn rename_moves_every_reference() {
        let mut cfg = cfg();
        assert!(rename_group(&mut cfg, "Work", "Job"));
        assert_eq!(cfg.partitions, ["Job"]);
        assert_eq!(cfg.manual["a.txt"], "Job");
        assert_eq!(cfg.manual["b.txt"], "Apps");
        assert_eq!(cfg.collapsed, ["Job"]);
        assert_eq!(cfg.pos["Job"], (3, 2));
        assert_eq!(cfg.sizes["Job"], (4, 3));
        assert_eq!(cfg.merges[0][0], "Job");
        assert_eq!(cfg.active_tab["Job"], "Job");
        assert!(!rename_group(&mut cfg, "Nope", "X"));
    }

    #[test]
    fn delete_unassigns_but_keeps_icons_and_merges() {
        let mut cfg = cfg();
        cfg.merges[0].push("Docs".into());
        assert!(delete_group(&mut cfg, "Work"));
        assert!(cfg.partitions.is_empty());
        assert!(!cfg.manual.contains_key("a.txt")); // falls back to classification
        assert_eq!(cfg.manual["b.txt"], "Apps");
        assert!(cfg.collapsed.is_empty() && cfg.pos.is_empty() && cfg.sizes.is_empty());
        assert_eq!(cfg.merges, [vec!["Apps".to_string(), "Docs".into()]]);
        assert!(cfg.active_tab.is_empty());
        assert!(!delete_group(&mut cfg, "Work"));
    }

    #[test]
    fn names_must_not_clash_with_any_box() {
        let cfg = cfg();
        let defs = all_defs(&cfg);
        assert!(name_ok(&cfg, &defs, "Photos 2026", None));
        assert!(!name_ok(&cfg, &defs, "work", None)); // partition, any case
        assert!(!name_ok(&cfg, &defs, &defs[defs.len() - 1].name, None)); // built-in
        assert!(!name_ok(&cfg, &defs, "a|b", None));
        assert!(!name_ok(&cfg, &defs, "  ", None));
        assert!(name_ok(&cfg, &defs, "Work", Some("Work"))); // rename to itself
        assert_eq!(default_name(&cfg, &defs, "Work"), "Work 2");
    }

    #[test]
    fn icon_rename_keeps_assignment_and_loose_cell() {
        let mut cfg = cfg();
        rename_icon(&mut cfg, "A.TXT", "z.txt");
        assert_eq!(cfg.manual["z.txt"], "Work");
        rename_icon(&mut cfg, "c.txt", "d.txt");
        assert_eq!(cfg.loose["d.txt"], (7, 1));
        assert!(is_loose(&cfg, "D.TXT"));
        cfg.manual.insert("d.txt".into(), "Work".into());
        assert!(!is_loose(&cfg, "d.txt")); // manual wins over a stale loose cell
    }

    #[test]
    fn empty_partition_shows_and_size_wins() {
        let plans = plan(&[0, 12, 0], &[false; 3], &[true, false, false], &[None, Some((3, 3)), None], 16, 9);
        assert_eq!(plans.len(), 2); // the unforced empty group stays hidden
        assert_eq!((plans[0].cols, plans[0].rows), (2, 2)); // empty box: title + one row
        assert_eq!((plans[1].cols, plans[1].rows), (3, 3)); // stored size, overflow scrolls
        assert_eq!(plans[1].cells.len(), 12);
        let tall = plan(&[200], &[false], &[false], &[None], 16, 9);
        assert_eq!(tall[0].rows, 9); // capped at the grid, rest scrolls
        let collapsed = plan(&[12], &[true], &[false], &[Some((4, 5))], 16, 9);
        assert_eq!((collapsed[0].cols, collapsed[0].rows), (4, 1)); // size width kept, one row tall
    }

    #[test]
    fn hue_is_stable_per_box() {
        assert_eq!(hue_of("Work"), hue_of("Work"));
        assert_ne!(hue_of("Work"), hue_of("folder:D:\\Pics"));
    }

    #[test]
    fn scroll_and_bounds_clamp() {
        assert_eq!(scroll_range(12, 3, 3, 99), (2, 2)); // 4 content rows, 2 visible
        assert_eq!(scroll_range(12, 3, 3, -1), (0, 2));
        assert_eq!(scroll_range(4, 3, 3, 1), (0, 0));
        assert_eq!(scroll_range(0, 3, 3, 1), (0, 0));
        // a box on a left-hand monitor (negative columns) is not pulled onto the primary
        assert_eq!(clamp_in_bounds(-8, 0, 3, 2, (-10, 0, 15, 8)), (-8, 0));
        assert_eq!(clamp_in_bounds(-99, 99, 3, 2, (-10, 0, 15, 8)), (-10, 7));
        assert_eq!(clamp_in_bounds(99, -1, 3, 2, (-10, 0, 15, 8)), (13, 0));
        assert_eq!(parse_kcr("My|Box|3|2"), Some(("My|Box".into(), 3, 2)));
        assert_eq!(parse_kcr("x|y"), None);
    }

    #[test]
    fn boxes_do_not_overlap_and_partition_takes_manual_only() {
        let plans = plan(&[12, 4, 8, 3, 5], &[false; 5], &[false; 5], &[None; 5], 16, 9);
        let mut seen = std::collections::HashSet::new();
        for p in &plans {
            for c in &p.cells { assert!(seen.insert(*c), "cell {c:?} reused"); }
            assert!(p.col + p.cols <= 17);
        }
        // a partition never claims by rule; a manual assignment to it beats rules
        let mut cfg = cfg();
        cfg.custom.push(crate::desktop::groups::GroupDef { name: "Docs".into(), exts: vec!["txt".into()], keys: vec![], collapsed: false, custom: true, partition: false });
        let defs = all_defs(&cfg);
        let work = defs.iter().position(|d| d.partition).unwrap();
        assert_eq!(defs[crate::desktop::groups::classify("a.txt", false, &defs, &cfg.manual)].name, "Work");
        assert_eq!(crate::desktop::groups::classify("other.txt", false, &defs, &cfg.manual), 0); // rule group, not the partition
        assert!(work > 0 && work < defs.len() - 8); // partitions sit before the built-ins
    }
}
