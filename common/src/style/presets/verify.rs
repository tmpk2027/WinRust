//! Read-back comparison for an applied preset: which keys still differ from what was asked.
use super::LookPreset;
#[cfg(test)]
use super::{DesktopLayout, TopIslandSizes};

fn norm_colors(colors: Option<[u32; 7]>) -> Option<[u32; 7]> {
    colors.filter(|c| c.iter().any(|&v| v != u32::MAX))
}

/// The keys whose read-back value differs from the preset. Parts the preset does not carry
/// (`pins`/`unpinned`/`desktop`/`top_island` as `None`) are not compared: applying left
/// them alone on purpose.
pub(super) fn mismatches(want: &LookPreset, got: &LookPreset) -> Vec<&'static str> {
    let mut out = Vec::new();
    let mut check = |key: &'static str, same: bool| {
        if !same {
            out.push(key);
        }
    };
    check("style", want.style == got.style);
    check("side", want.side == got.side);
    check("autohide", want.autohide == got.autohide);
    check("bar-size", want.bar_size == got.bar_size);
    check("icon-size", want.icon_size == got.icon_size);
    check("opacity", want.opacity == got.opacity);
    check("align-left", want.align_left == got.align_left);
    check("start-left", want.start_left == got.start_left);
    check("floating", want.floating == got.floating);
    check("island-align", want.island_align == got.island_align);
    check("island-size", want.island_size == got.island_size);
    check("corners", want.corners == got.corners);
    check("icons", want.icons == got.icons);
    check("colors", norm_colors(want.colors) == norm_colors(got.colors));
    if want.pins.is_some() {
        check("pins", want.pins == got.pins);
    }
    if want.unpinned.is_some() {
        check("unpinned", want.unpinned == got.unpinned);
    }
    if want.desktop.is_some() {
        check("desktop", want.desktop == got.desktop);
    }
    if want.top_island.is_some() {
        check("top-island", want.top_island == got.top_island);
    }
    out
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mismatches_name_only_what_differs() {
        let want = LookPreset {
            desktop: Some(DesktopLayout::default()),
            top_island: Some(TopIslandSizes::default()),
            pins: Some(vec!["a.lnk".into()]),
            ..LookPreset::default()
        };
        assert!(mismatches(&want, &want.clone()).is_empty());
        let mut got = want.clone();
        got.island_size = 80;
        got.desktop = Some(DesktopLayout { groups: true, ..DesktopLayout::default() });
        got.pins = Some(vec![]);
        assert_eq!(mismatches(&want, &got), ["island-size", "pins", "desktop"]);
        // parts the preset does not carry are left alone and not compared
        let mut bare = want.clone();
        bare.desktop = None;
        bare.top_island = None;
        bare.pins = None;
        assert!(mismatches(&bare, &got).iter().all(|k| !matches!(*k, "desktop" | "top-island" | "pins")));
        // no custom colours and all-cleared colours are the same read-back
        let mut cleared = want.clone();
        cleared.colors = Some([u32::MAX; 7]);
        assert!(mismatches(&cleared, &want).is_empty());
    }
}
