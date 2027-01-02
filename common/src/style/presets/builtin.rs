//! The built-in layout presets: four ready-made arrangements next to the user's own three
//! slots. They are plain `LookPreset` values, so applying one goes through the same setters
//! and read-back as a saved slot. A built-in never carries pinned-apps lists or own colours
//! (`pins`/`unpinned`/`colors` are `None`): switching to it rearranges the bar, islands and
//! desktop without touching which apps are pinned or the colours the user picked. Built-ins
//! cannot be deleted or overwritten; copying one into an own slot makes it editable there.
use super::super::{AutoHide, BarAlign, Style};
#[cfg(test)]
use super::super::{Corners, Side};
use super::{DesktopLayout, LookPreset, TopIslandSizes};

pub const BUILTIN_PRESETS: usize = 4;

fn base(style: Style) -> LookPreset {
    LookPreset {
        style,
        desktop: Some(DesktopLayout::default()),
        top_island: Some(TopIslandSizes::default()),
        ..LookPreset::default()
    }
}

/// The four built-ins, in the order Settings lists them: colour glow centred, Apple dock,
/// compact, large and comfortable. Names live in Settings (they are user-visible texts).
pub fn builtin_presets() -> [LookPreset; BUILTIN_PRESETS] {
    let mut glow = base(Style::Glow);
    glow.island_align = BarAlign::Center;
    glow.island_size = 100;
    glow.desktop = Some(DesktopLayout { icon_style: 1, groups: true, ..DesktopLayout::default() });

    let mut dock = base(Style::Mac);
    dock.floating = true;
    dock.island_align = BarAlign::Center;
    dock.island_size = 100;
    dock.icon_size = 70;
    dock.desktop = Some(DesktopLayout { scale: 100, spacing: 115, icon_style: 1, arrow: false, groups: false, ..DesktopLayout::default() });

    let mut compact = base(Style::Smooth);
    compact.autohide = AutoHide::Smart;
    compact.bar_size = 0;
    compact.icon_size = 50;
    compact.align_left = true;
    compact.start_left = true;
    compact.island_align = BarAlign::Spread;
    compact.island_size = 80;
    compact.top_island = Some(TopIslandSizes { rest: 7, panel: 7 });
    compact.desktop = Some(DesktopLayout { scale: 75, label: 85, spacing: 85, icon_style: 2, label_lines: 1, arrow: false, groups: true });

    let mut large = base(Style::Smooth);
    large.bar_size = 2;
    large.icon_size = 100;
    large.island_align = BarAlign::Center;
    large.island_size = 125;
    large.top_island = Some(TopIslandSizes { rest: 2, panel: 2 });
    large.desktop = Some(DesktopLayout { scale: 125, label: 115, spacing: 115, icon_style: 1, label_lines: 2, arrow: true, groups: true });

    [glow, dock, compact, large]
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::desktop::{DESKTOP_LABELS, DESKTOP_SCALES, DESKTOP_SPACINGS};
    use super::super::super::{ICON_SIZES, ISLAND_SIZES};

    #[test]
    fn builtins_are_valid_and_distinct() {
        let all = builtin_presets();
        assert_eq!(all.len(), BUILTIN_PRESETS);
        for p in &all {
            assert!(p.bar_size <= 3 && ICON_SIZES.contains(&p.icon_size) && ISLAND_SIZES.contains(&p.island_size));
            assert!(p.opacity <= 100 && p.icons <= 2);
            assert!(p.pins.is_none() && p.unpinned.is_none() && p.colors.is_none());
            let d = p.desktop.expect("builtin carries the desktop");
            assert!(DESKTOP_SCALES.contains(&d.scale) && DESKTOP_LABELS.contains(&d.label) && DESKTOP_SPACINGS.contains(&d.spacing));
            assert!(d.icon_style <= 2 && (1..=3).contains(&d.label_lines));
            let t = p.top_island.expect("builtin carries the top island");
            assert!(t.rest <= 7 && t.panel <= 7);
            assert_eq!(p.side, Side::Bottom);
            assert_eq!(p.corners, Corners::Style);
        }
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }
}
