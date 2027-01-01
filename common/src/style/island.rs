//! Island row alignment and size: how the whole row of capsules/groups sits
//! along the bar (spread out as before, or compacted and put left/centre/right),
//! and how tall the capsules are. Files in %APPDATA%\WinRust, re-read once a second.
use super::CachedU8;
use std::io;

/// Where the compacted island row sits. `Spread` is the old layout: gear at one
/// end, app row centred, tray/system/clock at the other end.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BarAlign {
    Spread,
    Center,
    Right,
    Left,
}

pub const ISLAND_ALIGNS: [BarAlign; 4] = [BarAlign::Spread, BarAlign::Center, BarAlign::Right, BarAlign::Left];
pub const ISLAND_SIZES: [u8; 7] = [50, 70, 80, 90, 100, 110, 125];

static ALIGN: CachedU8 = CachedU8::new("island-align.txt", 1); // centre: the whole row centred, not just the apps
static SIZE: CachedU8 = CachedU8::new("island-size.txt", 100);

fn align_of(code: u8) -> BarAlign {
    ISLAND_ALIGNS.get(code as usize).copied().unwrap_or(BarAlign::Center)
}

/// The island alignment; centre until the user picks another.
pub fn island_align() -> BarAlign {
    align_of(ALIGN.get(|s| s.and_then(|s| s.trim().parse().ok()).unwrap_or(1)))
}

pub fn try_set_island_align(a: BarAlign) -> io::Result<()> {
    ALIGN.set(a as u8, &(a as u8).to_string())
}

pub fn set_island_align(a: BarAlign) {
    let _ = try_set_island_align(a);
}

fn size_of(v: u8) -> u8 {
    if ISLAND_SIZES.contains(&v) { v } else { 100 }
}

/// Capsule height as a percentage of the normal island height.
pub fn island_size() -> u8 {
    size_of(SIZE.get(|s| s.and_then(|s| s.trim().parse().ok()).unwrap_or(100)))
}

pub fn try_set_island_size(v: u8) -> io::Result<()> {
    let v = size_of(v);
    SIZE.set(v, &v.to_string())
}

pub fn set_island_size(v: u8) {
    let _ = try_set_island_size(v);
}

/// Left edge of a compacted row `row_w` wide on a bar `axis` long, keeping
/// `edge` px of air at the end it hugs. A row wider than the bar starts at
/// `edge` and overflows the far end rather than sliding off the near one.
pub const fn align_start(align: BarAlign, axis: i32, row_w: i32, edge: i32) -> i32 {
    let edge = if edge > 0 { edge } else { 0 };
    let start = match align {
        BarAlign::Spread | BarAlign::Left => edge,
        BarAlign::Center => (axis - row_w) / 2,
        BarAlign::Right => axis - edge - row_w,
    };
    if start < edge { edge } else { start }
}

/// `v` scaled by an island-size percentage, rounded, never below 1.
pub const fn island_scaled(v: i32, pct: u8) -> i32 {
    let scaled = (v * pct as i32 + 50) / 100;
    if scaled < 1 { 1 } else { scaled }
}

pub(super) fn invalidate() {
    ALIGN.invalidate();
    SIZE.invalidate();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn align_and_size_codes_are_checked() {
        assert_eq!(ISLAND_ALIGNS.map(|a| align_of(a as u8)), ISLAND_ALIGNS);
        assert_eq!(align_of(9), BarAlign::Center);
        for v in ISLAND_SIZES {
            assert_eq!(size_of(v), v);
        }
        assert_eq!(size_of(0), 100);
        assert_eq!(size_of(200), 100);
    }

    #[test]
    fn a_compacted_row_lands_where_it_is_told() {
        // a 600 px row on a 1728 px bar, 22 px of edge air
        assert_eq!(align_start(BarAlign::Left, 1728, 600, 22), 22);
        assert_eq!(align_start(BarAlign::Center, 1728, 600, 22), 564);
        assert_eq!(align_start(BarAlign::Right, 1728, 600, 22), 1106);
        // centred means the same air both sides
        let x = align_start(BarAlign::Center, 1728, 601, 22);
        assert!((x - (1728 - 601 - x)).abs() <= 1);
        // too wide: pinned to the near edge, never off-screen
        assert_eq!(align_start(BarAlign::Center, 500, 600, 22), 22);
        assert_eq!(align_start(BarAlign::Right, 500, 600, 22), 22);
    }

    #[test]
    fn island_size_scales_the_height() {
        assert_eq!(island_scaled(56, 100), 56);
        assert_eq!(island_scaled(56, 80), 45);
        assert_eq!(island_scaled(56, 125), 70);
        assert_eq!(island_scaled(1, 80), 1);
    }
}
