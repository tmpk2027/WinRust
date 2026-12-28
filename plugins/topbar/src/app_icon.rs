//! The app-icon size rule, kept free of Windows calls so it can be tested on any host.
//!
//! Two settings decide it: the bar size (small / normal / large / very small) and the app-icon size
//! (Auto, or 16 / 20 / 24 / 28 / 32 px). Auto follows Explorer: 16 / 24 / 32 px with the
//! bar size. The general "Icons" percentage scales status symbols and automatic button icons.
//! Applying it to app icons on top of Auto made the default 48 px
//! bar draw 14 px app icons (#490).

/// The app-icon sizes the settings offer, logical px; anything else in the file reads as the nearest one.
pub const APP_ICON_SIZES: [u32; 5] = [16, 20, 24, 28, 32];

/// What Auto draws: Explorer's icon for each bar size (small / normal / large / very small).
const AUTO: [i32; 4] = [16, 24, 32, 16];

/// The nearest offered size to `v` (a tie keeps the smaller one: 30 -> 28).
pub fn nearest(v: u32) -> i32 {
    APP_ICON_SIZES
        .iter()
        .copied()
        .min_by_key(|&s| s.abs_diff(v))
        .unwrap_or(24) as i32
}

/// The app icon's size in logical px, before the display scale: follows the bar size when
/// `setting` is 0 (Auto), else the chosen size rounded to the nearest one offered.
/// `icons_pct` is the general "Icons" percentage; see the module comment for why Auto ignores it.
pub fn logical(bar_size: u8, icons_pct: u8, setting: u32) -> i32 {
    let _ = icons_pct; // the general "Icons" percentage is for the bar's other symbols, not the app icon
    match setting {
        0 => AUTO[bar_size as usize % AUTO.len()],
        px => nearest(px),
    }
}

/// Source size an icon drawn at `display` px is loaded at: at least 64, twice the drawn size, at most 256.
/// Loading at exactly the drawn size left nothing for the running/hover grow (1.28x / 1.18x, the dock's 1.35x
/// magnification) or a denser monitor, so DrawIconEx stretched a 24 px bitmap and it came out jagged; the
/// shell renders the bigger source from the app's largest image and GDI+ scales it down smoothly. The cap
/// keeps a 256 px jumbo bitmap (256 KB with its pixels) out of every cache entry.
pub fn load_px(display: i32) -> i32 {
    display.saturating_mul(2).clamp(64, 256)
}

/// How much bigger a running app's icon is drawn: `t` eases 0..1 as the app opens/closes, so the
/// icon glides instead of jumping. The button slot never changes, so neighbours never move.
pub fn running_scale(t: f32) -> f32 { 1.0 + 0.28 * t.clamp(0.0, 1.0) }

/// The fixed taskbar button size includes Start, shortcuts and power. Keep a logical pixel
/// free on either side when the bar compresses its buttons.
pub fn navigation_px(setting: u32, scale: f32, slot: i32) -> Option<i32> {
    if !APP_ICON_SIZES.contains(&setting) { return None; }
    let margin = (scale as i32).max(1);
    Some(((setting as f32 * scale).round() as i32).min(slot - 2 * margin).max(1))
}

/// The requested width includes the gap between the two tiles.
pub fn start_tile(px: Option<i32>, gap: i32, original: i32) -> i32 {
    px.map_or(original, |width| (width / 2 - gap).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_icons_keep_auto_and_invalid_values_on_the_original_path() {
        for setting in [0, 1, 15, 21, 33, u32::MAX] {
            assert_eq!(navigation_px(setting, 1.0, 56), None);
        }
    }

    #[test]
    fn icons_load_supersampled_for_the_grow_and_dense_displays() {
        assert_eq!(load_px(16), 64);
        assert_eq!(load_px(24), 64);
        assert_eq!(load_px(32), 64);
        assert_eq!(load_px(48), 96);
        assert_eq!(load_px(64), 128);
        assert_eq!(load_px(200), 256);
        assert_eq!(load_px(0), 64);
        // the source always covers the running grow with room to spare
        for display in [16, 24, 32, 48, 64] {
            assert!(load_px(display) as f32 >= display as f32 * running_scale(1.0) * 1.5);
        }
    }

    #[test]
    fn running_icon_grows_smoothly_and_clamps() {
        assert_eq!(running_scale(0.0), 1.0);
        assert!((running_scale(1.0) - 1.28).abs() < 0.001);
        assert_eq!(running_scale(2.0), running_scale(1.0));
        assert_eq!(running_scale(-1.0), 1.0);
    }

    #[test]
    fn navigation_icons_scale_once_and_leave_room_in_crowded_buttons() {
        for size in APP_ICON_SIZES {
            assert_eq!(navigation_px(size, 1.0, 56), Some(size as i32));
        }
        assert_eq!(navigation_px(24, 1.25, 70), Some(30));
        assert_eq!(navigation_px(24, 2.0, 112), Some(48));
        assert_eq!(navigation_px(32, 1.0, 16), Some(14));
        assert_eq!(navigation_px(32, 1.0, 0), Some(1));
        assert_eq!(start_tile(Some(24), 1, 6), 11);
        assert_eq!(start_tile(Some(48), 2, 12), 22);
        assert_eq!(start_tile(None, 1, 6), 6);
        assert_eq!(start_tile(Some(1), 1, 6), 1);
    }

    #[test]
    fn auto_follows_the_bar_size_not_the_icon_percentage() {
        // a normal bar draws Explorer's 24 px icon whatever the "Icons" percentage says
        assert_eq!(logical(1, 60, 0), 24);
        assert_eq!(logical(1, 100, 0), 24);
        assert_eq!(logical(0, 60, 0), 16);
        assert_eq!(logical(2, 60, 0), 32);
        assert_eq!(logical(3, 60, 0), 16); // very small: the small bar's icon
    }

    #[test]
    fn a_chosen_size_is_used_as_offered() {
        assert_eq!(logical(1, 60, 16), 16);
        assert_eq!(logical(1, 60, 24), 24);
        assert_eq!(logical(1, 60, 32), 32);
        assert_eq!(logical(1, 60, 21), 20); // nearest
        assert_eq!(logical(1, 60, 30), 28); // a tie keeps the first
        assert_eq!(logical(1, 60, 99), 32);
    }
}
