//! Pure collage geometry: where each picture goes on the canvas. No Windows calls, so the
//! rules (2-12 pictures, row / column / grid, gap, canvas caps) are unit-tested as they are.

pub(crate) const MIN_PICTURES: usize = 2;
pub(crate) const MAX_PICTURES: usize = 12;
/// 48M pixels = 192 MB of BGRA: past that the PNG is unwieldy and the encode risks the
/// release build's abort-on-failed-allocation, so a bigger collage is scaled down whole.
pub(crate) const MAX_CANVAS_PIXELS: u64 = 48_000_000;
pub(crate) const MAX_CANVAS_SIDE: u32 = 16_384;
/// One picture's long side in the collage: phone photos are ~4000 px, 12 of them side by
/// side at full size would be a 48 000 px strip nobody can open.
const MAX_CELL_SIDE: u32 = 2_048;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Layout { Row, Column, Grid }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Bg { White, Black, Transparent }

impl Bg {
    /// The canvas fill, BGRA. Transparent keeps the pictures' own alpha in the PNG.
    pub(crate) fn bgra(self) -> [u8; 4] {
        match self { Bg::White => [255, 255, 255, 255], Bg::Black => [0, 0, 0, 255], Bg::Transparent => [0, 0, 0, 0] }
    }
}

/// The spacing / background presets the dialog offers, in dialog order: (gap px, background).
/// The gap is also the outer padding, so a preset looks the same at the edges as between.
pub(crate) const STYLES: [(u32, Bg); 6] = [
    (0, Bg::White), (12, Bg::White), (32, Bg::White),
    (12, Bg::Black), (32, Bg::Black), (12, Bg::Transparent),
];

/// A file name the collage command is offered for. The decoder is WIC, so this is every
/// still picture Windows ships a codec for (HEIC/AVIF need their Store codec, and a file
/// without one is reported by name when it fails, not silently dropped).
pub(crate) fn is_picture_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && matches!(
        ext.to_ascii_lowercase().as_str(),
        "jpg" | "jpeg" | "jfif" | "png" | "bmp" | "gif" | "tif" | "tiff" | "webp" | "heic" | "heif" | "avif"))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Cell { pub x: u32, pub y: u32, pub w: u32, pub h: u32 }

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Plan { pub canvas_w: u32, pub canvas_h: u32, pub cells: Vec<Cell> }

/// Grid columns for `n` pictures: near-square, wider than tall (12 -> 4x3, 6 -> 3x2, 3 -> 2x2).
pub(crate) fn grid_cols(n: usize) -> u32 {
    let mut cols = 1u32;
    while (cols as usize) * (cols as usize) < n { cols += 1; }
    cols
}

fn median(mut values: Vec<u32>) -> u32 {
    values.sort_unstable();
    values[values.len() / 2]
}

/// `value` scaled by `num / den`, rounded, at least 1.
fn scaled(value: u32, num: u32, den: u32) -> u32 {
    ((value as u64 * num as u64 + den as u64 / 2) / den.max(1) as u64).max(1) as u32
}

/// Where `sizes` (each picture's pixel size, upright) go for `layout` with `gap` between
/// them and around the edge. Row: one common height (the median, capped), widths keep each
/// aspect. Column: the same turned. Grid: uniform cells of the median aspect, pictures
/// cover-cropped into them by the renderer. None for an empty set or a zero size.
pub(crate) fn plan(sizes: &[(u32, u32)], layout: Layout, gap: u32) -> Option<Plan> {
    if sizes.is_empty() || sizes.iter().any(|&(w, h)| w == 0 || h == 0) { return None; }
    let cells: Vec<Cell> = match layout {
        Layout::Row => {
            let height = median(sizes.iter().map(|&(_, h)| h).collect()).min(MAX_CELL_SIDE);
            let mut x = gap;
            sizes.iter().map(|&(w, h)| {
                // a panorama is capped and cover-cropped by the renderer, not stretched
                // into a strip that shrinks every other picture via the canvas cap
                let cell = Cell { x, y: gap, w: scaled(w, height, h).min(MAX_CELL_SIDE * 2), h: height };
                x += cell.w + gap;
                cell
            }).collect()
        }
        Layout::Column => {
            let width = median(sizes.iter().map(|&(w, _)| w).collect()).min(MAX_CELL_SIDE);
            let mut y = gap;
            sizes.iter().map(|&(w, h)| {
                let cell = Cell { x: gap, y, w: width, h: scaled(h, width, w).min(MAX_CELL_SIDE * 2) };
                y += cell.h + gap;
                cell
            }).collect()
        }
        Layout::Grid => {
            let (mut w, mut h) = (median(sizes.iter().map(|&(w, _)| w).collect()),
                                  median(sizes.iter().map(|&(_, h)| h).collect()));
            let long = w.max(h);
            if long > MAX_CELL_SIDE { (w, h) = (scaled(w, MAX_CELL_SIDE, long), scaled(h, MAX_CELL_SIDE, long)); }
            let cols = grid_cols(sizes.len());
            sizes.iter().enumerate().map(|(i, _)| {
                let (col, row) = (i as u32 % cols, i as u32 / cols);
                Cell { x: gap + col * (w + gap), y: gap + row * (h + gap), w, h }
            }).collect()
        }
    };
    let canvas_w = cells.iter().map(|c| c.x + c.w).max().unwrap_or(0) + gap;
    let canvas_h = cells.iter().map(|c| c.y + c.h).max().unwrap_or(0) + gap;
    Some(cap(Plan { canvas_w, canvas_h, cells }))
}

/// The whole plan scaled down to the canvas caps, cell edges mapped through the same
/// factor so neighbours neither overlap nor drift apart.
fn cap(plan: Plan) -> Plan {
    let pixels = plan.canvas_w as u64 * plan.canvas_h as u64;
    let side = plan.canvas_w.max(plan.canvas_h);
    if pixels <= MAX_CANVAS_PIXELS && side <= MAX_CANVAS_SIDE { return plan; }
    let by_pixels = (MAX_CANVAS_PIXELS as f64 / pixels as f64).sqrt();
    let by_side = MAX_CANVAS_SIDE as f64 / side as f64;
    let f = by_pixels.min(by_side);
    let map = |v: u32| (v as f64 * f) as u32;
    let cells = plan.cells.iter().map(|c| Cell {
        x: map(c.x), y: map(c.y),
        w: map(c.x + c.w).saturating_sub(map(c.x)).max(1),
        h: map(c.y + c.h).saturating_sub(map(c.y)).max(1),
    }).collect();
    Plan { canvas_w: map(plan.canvas_w).max(1), canvas_h: map(plan.canvas_h).max(1), cells }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picture_names_by_extension() {
        for name in ["a.jpg", "B.JPEG", "c.PnG", "d.heic", "e.avif", "f.webp", "g.tiff"] {
            assert!(is_picture_name(name), "{name}");
        }
        for name in ["a.txt", "noext", ".png", "a.png.txt", "a."] {
            assert!(!is_picture_name(name), "{name}");
        }
    }

    #[test]
    fn grid_is_near_square_and_wider_than_tall() {
        let cols: Vec<u32> = (2..=12).map(grid_cols).collect();
        assert_eq!(cols, [2, 2, 2, 3, 3, 3, 3, 3, 4, 4, 4]);
    }

    #[test]
    fn row_shares_the_median_height_and_keeps_aspects() {
        let p = plan(&[(4000, 3000), (3000, 3000), (2000, 1000)], Layout::Row, 10).unwrap();
        // median height 3000 capped to 2048; widths follow each aspect
        assert_eq!(p.cells[0], Cell { x: 10, y: 10, w: 2731, h: 2048 });
        assert_eq!(p.cells[1], Cell { x: 2751, y: 10, w: 2048, h: 2048 });
        assert_eq!(p.cells[2], Cell { x: 4809, y: 10, w: 4096, h: 2048 });
        assert_eq!((p.canvas_w, p.canvas_h), (8915, 2068));
    }

    #[test]
    fn column_shares_the_median_width() {
        let p = plan(&[(1000, 500), (1000, 1000)], Layout::Column, 0).unwrap();
        assert_eq!(p.cells, [Cell { x: 0, y: 0, w: 1000, h: 500 }, Cell { x: 0, y: 500, w: 1000, h: 1000 }]);
        assert_eq!((p.canvas_w, p.canvas_h), (1000, 1500));
    }

    #[test]
    fn grid_cells_are_uniform_with_gap_as_padding_too() {
        let sizes = [(800, 600); 5];
        let p = plan(&sizes, Layout::Grid, 12).unwrap();
        assert_eq!(p.cells[0], Cell { x: 12, y: 12, w: 800, h: 600 });
        assert_eq!(p.cells[2], Cell { x: 1636, y: 12, w: 800, h: 600 }); // 3 columns
        assert_eq!(p.cells[3], Cell { x: 12, y: 624, w: 800, h: 600 });
        assert_eq!((p.canvas_w, p.canvas_h), (2448, 1236));
    }

    #[test]
    fn a_huge_collage_is_scaled_down_whole_without_overlaps() {
        let sizes = [(8000, 6000); 12];
        for layout in [Layout::Row, Layout::Column, Layout::Grid] {
            let p = plan(&sizes, layout, 32).unwrap();
            assert!(p.canvas_w <= MAX_CANVAS_SIDE && p.canvas_h <= MAX_CANVAS_SIDE, "{layout:?}");
            assert!(p.canvas_w as u64 * p.canvas_h as u64 <= MAX_CANVAS_PIXELS + p.canvas_w as u64, "{layout:?}");
            for a in &p.cells {
                assert!(a.w >= 1 && a.h >= 1 && a.x + a.w <= p.canvas_w && a.y + a.h <= p.canvas_h, "{layout:?} {a:?}");
                for b in &p.cells {
                    if a != b {
                        assert!(a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y,
                                "{layout:?} overlap {a:?} {b:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_panorama_does_not_shrink_the_whole_row() {
        let p = plan(&[(12000, 1000), (3000, 2000)], Layout::Row, 0).unwrap();
        assert_eq!(p.cells[0].w, MAX_CELL_SIDE * 2); // capped, cover-cropped when rendered
        assert_eq!(p.cells[1].h, 2000);
        let p = plan(&[(1000, 12000), (2000, 3000)], Layout::Column, 0).unwrap();
        assert_eq!(p.cells[0].h, MAX_CELL_SIDE * 2);
    }

    #[test]
    fn empty_or_zero_sizes_have_no_plan() {
        assert_eq!(plan(&[], Layout::Grid, 0), None);
        assert_eq!(plan(&[(0, 100), (100, 100)], Layout::Row, 0), None);
    }

    #[test]
    fn styles_cover_gap_and_background_presets() {
        assert!(STYLES.iter().any(|&(gap, _)| gap == 0));
        for bg in [Bg::White, Bg::Black, Bg::Transparent] {
            assert!(STYLES.iter().any(|&(_, b)| b == bg), "{bg:?}");
        }
        assert_eq!(Bg::Transparent.bgra()[3], 0);
    }
}
