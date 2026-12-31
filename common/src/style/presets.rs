//! "My presets": three saved looks the user can switch back to in one tap (after DeskGlaze's
//! saved layouts). A preset is the whole shared appearance Settings can already read and write —
//! style, bar edge, auto-hide, sizes, opacity, alignment, island alignment/size, corners, icon
//! variant, floating, own colours — plus the pinned-apps order list (`topbar-pin-order.txt`) and
//! the unpinned list (`topbar-taskband\unpinned.txt`) verbatim. It never creates or deletes the
//! pinned shortcuts themselves: restoring writes those two lists back, so the pins that still
//! exist return to the saved order and hidden state. Slots live in `look-presets.txt` next to
//! the other shared files; a slot with no section is empty.
use super::{
    AutoHide, BarAlign, Corners, Side, Style, align_left, autohide_mode, bar_opacity, bar_size,
    corners, custom_colors, data_dir, floating, icon_size, island_align, island_size, read_or_missing,
    side, start_left, style, tiling_top, try_set_align_left, try_set_autohide_mode, try_set_bar_opacity,
    try_set_bar_size, try_set_corners, try_set_custom_color, try_set_floating, try_set_icon_size,
    try_set_island_align, try_set_island_size, try_set_side, try_set_start_left, try_set_style,
    write_atomic_bytes,
};
mod text;

use std::{
    io,
    path::{Path, PathBuf},
};
use text::{parse_presets, presets_text};

pub const PRESET_SLOTS: usize = 3;
const FILE: &str = "look-presets.txt";

/// One saved look. `pins`/`unpinned` are `None` when the list file did not exist at capture:
/// applying then leaves the current list alone instead of clearing it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LookPreset {
    pub style: Style,
    pub side: Side,
    pub autohide: AutoHide,
    pub bar_size: u8,
    pub icon_size: u8,
    pub opacity: u8,
    pub align_left: bool,
    pub start_left: bool,
    pub floating: bool,
    pub island_align: BarAlign,
    pub island_size: u8,
    pub corners: Corners,
    pub icons: u8,
    pub colors: Option<[u32; 7]>,
    pub pins: Option<Vec<String>>,
    pub unpinned: Option<Vec<String>>,
}

impl Default for LookPreset {
    fn default() -> LookPreset {
        LookPreset {
            style: super::DEFAULT_STYLE,
            side: Side::Bottom,
            autohide: AutoHide::Off,
            bar_size: 1,
            icon_size: 60,
            opacity: 100,
            align_left: false,
            start_left: false,
            floating: false,
            island_align: BarAlign::Center,
            island_size: 100,
            corners: Corners::Style,
            icons: 0,
            colors: None,
            pins: None,
            unpinned: None,
        }
    }
}

fn appdata() -> io::Result<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "APPDATA"))
}

fn pin_order_file() -> io::Result<PathBuf> {
    Ok(appdata()?.join("topbar-pin-order.txt"))
}

fn unpinned_file() -> io::Result<PathBuf> {
    Ok(appdata()?.join(r"topbar-taskband\unpinned.txt"))
}

/// The list at `path`, one entry a line; `None` when there is no file. Any other read error is
/// returned: a list that could not be read must not be saved (or restored) as an empty one.
fn read_list(path: &Path) -> io::Result<Option<Vec<String>>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text.lines().map(|l| l.trim_end_matches('\r').to_string()).filter(|l| !l.trim().is_empty()).collect())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The appearance as it is now. Fails only when a pinned-apps list exists but cannot be read.
pub fn capture_preset() -> io::Result<LookPreset> {
    Ok(LookPreset {
        style: style(),
        side: if tiling_top() { Side::Top } else { side() },
        autohide: autohide_mode(),
        bar_size: bar_size(),
        icon_size: icon_size(),
        opacity: bar_opacity(),
        align_left: align_left(),
        start_left: start_left(),
        floating: floating(),
        island_align: island_align(),
        island_size: island_size(),
        corners: corners(),
        icons: crate::icons::variant(),
        colors: custom_colors(),
        pins: read_list(&pin_order_file()?)?,
        unpinned: read_list(&unpinned_file()?)?,
    })
}

/// What applying could not write, by setting key; empty means everything landed.
pub struct PresetApplied {
    pub failed: Vec<&'static str>,
}

/// Writes the preset back through the same setters Settings uses, one by one: a refusal on one
/// setting does not stop the rest, and every refusal is named in the result.
pub fn apply_preset(p: &LookPreset) -> PresetApplied {
    let mut failed = Vec::new();
    let mut step = |key: &'static str, r: io::Result<()>| {
        if r.is_err() {
            failed.push(key);
        }
    };
    step("style", try_set_style(p.style));
    step("side", try_set_side(p.side));
    step("autohide", try_set_autohide_mode(p.autohide));
    step("bar-size", try_set_bar_size(p.bar_size));
    step("icon-size", try_set_icon_size(p.icon_size));
    step("align-left", try_set_align_left(p.align_left));
    step("start-left", try_set_start_left(p.start_left));
    step("floating", try_set_floating(p.floating));
    step("island-align", try_set_island_align(p.island_align));
    step("island-size", try_set_island_size(p.island_size));
    step("corners", try_set_corners(p.corners));
    step("icons", crate::icons::try_set_variant(p.icons));
    let colors = p.colors.unwrap_or([u32::MAX; 7]);
    let mut color_res = Ok(());
    for (i, &c) in colors.iter().enumerate() {
        if try_set_custom_color(i, (c != u32::MAX).then_some(c)).is_err() {
            color_res = Err(io::Error::new(io::ErrorKind::PermissionDenied, "colors.txt"));
        }
    }
    step("colors", color_res);
    step("opacity", try_set_bar_opacity(p.opacity));
    if let Some(pins) = &p.pins {
        step("pins", pin_order_file().and_then(|f| write_atomic_bytes(&f, pins.join("\n").as_bytes())));
    }
    if let Some(unpinned) = &p.unpinned {
        step("unpinned", unpinned_file().and_then(|f| write_atomic_bytes(&f, unpinned.join("\n").as_bytes())));
    }
    super::broadcast();
    PresetApplied { failed }
}

fn slots_path() -> io::Result<PathBuf> {
    let dir = data_dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "APPDATA"))?;
    let _ = super::data_file(FILE); // migrate a legacy copy first, like the other shared files
    Ok(dir.join(FILE))
}

/// The three slots. A file that exists but cannot be read is an error, never three empty
/// slots: saving over it would throw the saved presets away.
pub fn read_presets() -> io::Result<[Option<LookPreset>; PRESET_SLOTS]> {
    Ok(parse_presets(&read_or_missing(&slots_path()?)?))
}

fn write_slots(slots: &[Option<LookPreset>; PRESET_SLOTS]) -> io::Result<()> {
    write_atomic_bytes(&slots_path()?, presets_text(slots).as_bytes())
}

/// Saves `p` into slot `slot` (0-based), replacing what was there; the other slots stay.
pub fn save_preset(slot: usize, p: &LookPreset) -> io::Result<()> {
    let mut slots = read_presets()?;
    let Some(cell) = slots.get_mut(slot) else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "preset slot"));
    };
    *cell = Some(p.clone());
    write_slots(&slots)
}

/// Empties slot `slot` (0-based); `false` when it was already empty.
pub fn clear_preset(slot: usize) -> io::Result<bool> {
    let mut slots = read_presets()?;
    let Some(cell) = slots.get_mut(slot) else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "preset slot"));
    };
    if cell.take().is_none() {
        return Ok(false);
    }
    write_slots(&slots)?;
    Ok(true)
}

