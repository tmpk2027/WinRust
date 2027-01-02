//! Launchpad geometry and filtering, pure so they are tested on any host: how many columns fit,
//! where a tile sits, which tile a point or an arrow key lands on, and the search ranking
//! (the same scoring as Start, pinyin included).

use crate::fly::PadApp;
use winrust_common::apps::{Query, rank_level, score_query};

/// Tile size in unscaled px: a 64 px icon, its name under it, air around both.
pub(super) const TILE_W: i32 = 132;
pub(super) const TILE_H: i32 = 124;
pub(super) const ICON: i32 = 64;
/// The search pill at the top and the air under it, unscaled.
pub(super) const HEAD_H: i32 = 148;

/// Columns that fit `w` (unscaled px), 3..=9: a phone-narrow window still gets a grid, an
/// ultrawide does not stretch one row across the whole desk.
pub(super) fn cols(w: i32) -> usize {
    ((w - 96) / TILE_W).clamp(3, 9) as usize
}

/// Rows that fit `h` under the header.
pub(super) fn rows(h: i32) -> usize {
    ((h - HEAD_H - 48) / TILE_H).max(1) as usize
}

/// The grid's top-left corner: centred as a block, under the header.
pub(super) fn origin(w: i32, h: i32, cols: usize, shown_rows: usize) -> (i32, i32) {
    let gw = cols as i32 * TILE_W;
    let gh = shown_rows as i32 * TILE_H;
    ((w - gw) / 2, HEAD_H + ((h - HEAD_H - gh) / 2).max(0))
}

/// Tile `i`'s rect (unscaled) given the grid origin and column count; `scroll` is in rows.
pub(super) fn tile(i: usize, cols: usize, scroll: usize, ox: i32, oy: i32) -> (i32, i32, i32, i32) {
    let (col, row) = ((i % cols) as i32, (i / cols).saturating_sub(scroll) as i32);
    let x = ox + col * TILE_W;
    let y = oy + row * TILE_H;
    (x, y, x + TILE_W, y + TILE_H)
}

/// The tile under a point, or None for the air around the grid (a click there closes).
pub(super) fn at(x: i32, y: i32, cols: usize, scroll: usize, ox: i32, oy: i32, n: usize) -> Option<usize> {
    if x < ox || y < oy {
        return None;
    }
    let (col, row) = (((x - ox) / TILE_W) as usize, ((y - oy) / TILE_H) as usize);
    if col >= cols {
        return None;
    }
    let i = (row + scroll) * cols + col;
    (i < n).then_some(i)
}

/// Where an arrow key puts the selection, and the first row the grid must then show.
/// `key`: 0 left, 1 right, 2 up, 3 down.
pub(super) fn arrow(key: u8, sel: usize, scroll: usize, cols: usize, visible: usize, n: usize) -> (usize, usize) {
    if n == 0 {
        return (0, 0);
    }
    let sel = match key {
        0 => sel.saturating_sub(1),
        1 => (sel + 1).min(n - 1),
        2 => sel.saturating_sub(cols),
        _ => (sel + cols).min(n - 1),
    };
    let row = sel / cols.max(1);
    (sel, scroll.clamp(row.saturating_sub(visible.saturating_sub(1)), row))
}

/// The apps to show, as indices into `apps`: everything in Start's order for an empty query,
/// else Start's ranking (kind of match, then most launched, then best match; a Chinese name's
/// pinyin matches after its own letters).
pub(super) fn rank(apps: &[PadApp], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return (0..apps.len()).collect();
    }
    let query = Query::new(&q);
    let mut v: Vec<(u8, u32, u8, usize)> = winrust_common::usage::with(|usage| apps.iter().enumerate().filter_map(|(i, a)| {
        let s = score_query(&a.lower, &a.initials, &query)
            .into_iter()
            .chain(a.aliases.iter().filter_map(|al| score_query(al, &winrust_common::apps::initials(al), &query)))
            .chain(a.pinyin.iter().filter_map(|(full, ini)| score_query(full, ini, &query)).map(|s| s + 4))
            .min()?;
        let u = usage.get(&a.lower).copied().unwrap_or(0);
        Some((rank_level(s), u32::MAX - u, s, i))
    }).collect());
    v.sort_unstable();
    v.into_iter().map(|x| x.3).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> PadApp {
        PadApp { name: name.into(), lower: name.to_lowercase(), initials: String::new(), pinyin: Vec::new(), aliases: Vec::new(), path: Vec::new(), is_store: false }
    }

    #[test]
    fn grid_fits_and_centres() {
        assert_eq!(cols(1920), 9);
        assert_eq!(cols(800), 5);
        assert_eq!(cols(320), 3);
        assert_eq!(rows(1080), 7);
        assert_eq!(rows(400), 1);
        let (ox, oy) = origin(1920, 1080, 7, 5);
        assert_eq!(ox, (1920 - 7 * TILE_W) / 2);
        assert!(oy >= HEAD_H);
        assert_eq!(tile(8, 7, 0, ox, oy), (ox + TILE_W, oy + TILE_H, ox + 2 * TILE_W, oy + 2 * TILE_H));
        assert_eq!(tile(8, 7, 1, ox, oy).1, oy); // scrolled a row: the second row is on top
    }

    #[test]
    fn points_and_arrows_land_on_tiles() {
        let (ox, oy) = (100, 200);
        assert_eq!(at(ox + 5, oy + 5, 4, 0, ox, oy, 10), Some(0));
        assert_eq!(at(ox + TILE_W + 5, oy + TILE_H + 5, 4, 0, ox, oy, 10), Some(5));
        assert_eq!(at(ox - 1, oy + 5, 4, 0, ox, oy, 10), None); // the air beside the grid
        assert_eq!(at(ox + 4 * TILE_W, oy, 4, 0, ox, oy, 10), None); // past the last column
        assert_eq!(at(ox + 3 * TILE_W, oy + 2 * TILE_H, 4, 0, ox, oy, 10), None); // past the last app
        assert_eq!(arrow(3, 1, 0, 4, 2, 20), (5, 0));
        assert_eq!(arrow(3, 5, 0, 4, 2, 20), (9, 1)); // the selection's row scrolls into view
        assert_eq!(arrow(2, 9, 1, 4, 2, 20), (5, 1));
        assert_eq!(arrow(0, 0, 0, 4, 2, 20), (0, 0));
        assert_eq!(arrow(1, 19, 3, 4, 2, 20), (19, 3));
        assert_eq!(arrow(3, 0, 0, 4, 2, 0), (0, 0));
    }

    #[test]
    fn rank_filters_like_start() {
        let apps = vec![app("Calculator"), app("Calendar"), app("Notepad")];
        assert_eq!(rank(&apps, ""), vec![0, 1, 2]);
        assert_eq!(rank(&apps, "cal"), vec![0, 1]);
        assert_eq!(rank(&apps, "note"), vec![2]);
        assert!(rank(&apps, "zzz").is_empty());
    }
}
