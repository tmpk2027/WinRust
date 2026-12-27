//! Desktop icon options beyond size/label: spacing, tile style, label lines, shortcut arrow.
//! Value files under %APPDATA%\WinRust, whitelist-validated on read, atomic writes; render-time
//! values are cached in atomics so a frame never reads the disk.
use super::*;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub(super) fn write_desktop_option(name: &str, value: &str) {
    let k = icons_marker().with_file_name(name);
    if let Some(parent) = k.parent() { let _ = fs::create_dir_all(parent); }
    let _ = winrust_common::style::write_atomic_bytes(&k, value.as_bytes());
}

fn read_desktop_option(name: &str) -> Option<String> {
    fs::read_to_string(icons_marker().with_file_name(name)).ok().map(|s| s.trim().to_string())
}

/// Icon grid spacing presets (percent of the size preset's cell).
pub(super) const DESKTOP_SPACINGS: [u32; 4] = [85, 100, 115, 130];

pub(super) fn desktop_spacing() -> u32 {
    read_desktop_option("desktop-spacing.txt").and_then(|s| s.parse::<u32>().ok())
        .filter(|v| DESKTOP_SPACINGS.contains(v)).unwrap_or(100)
}

pub(super) fn set_desktop_spacing_pct(spacing: u32) {
    write_desktop_option("desktop-spacing.txt", &spacing.to_string());
    unsafe { apply_icon_size(ST.with_borrow(|st| st.list)) };
}

/// Desktop icon tile styles: 0 classic, 1 glass (faint tile behind every icon), 2 minimal (outline only).
pub(super) const DESKTOP_STYLES: [u32; 3] = [0, 1, 2];

static ICON_STYLE: AtomicU32 = AtomicU32::new(u32::MAX);
pub(crate) fn desktop_icon_style() -> u32 {
    let cached = ICON_STYLE.load(Relaxed);
    if cached != u32::MAX { return cached; }
    let v = read_desktop_option("desktop-icon-style.txt").and_then(|s| s.parse::<u32>().ok())
        .filter(|v| DESKTOP_STYLES.contains(v)).unwrap_or(0);
    ICON_STYLE.store(v, Relaxed);
    v
}

pub(super) fn set_desktop_icon_style(style: u32) {
    ICON_STYLE.store(style, Relaxed);
    write_desktop_option("desktop-icon-style.txt", &style.to_string());
    unsafe { desk_alpha::invalidate_wallpaper(ST.with_borrow(|st| st.list)) };
}

/// Label lines shown for unselected icons (selected always expands fully).
pub(super) const DESKTOP_LABEL_LINES: [u32; 3] = [1, 2, 3];

static LABEL_LINES: AtomicU32 = AtomicU32::new(u32::MAX);
pub(crate) fn desktop_label_lines() -> u8 {
    let cached = LABEL_LINES.load(Relaxed);
    if cached != u32::MAX { return cached as u8; }
    let v = read_desktop_option("desktop-label-lines.txt").and_then(|s| s.parse::<u32>().ok())
        .filter(|v| DESKTOP_LABEL_LINES.contains(v)).unwrap_or(2);
    LABEL_LINES.store(v, Relaxed);
    v as u8
}

pub(super) fn set_desktop_label_lines(lines: u32) {
    LABEL_LINES.store(lines, Relaxed);
    write_desktop_option("desktop-label-lines.txt", &lines.to_string());
    unsafe { desk_alpha::clear_label_cache() };
    unsafe { apply_icon_size(ST.with_borrow(|st| st.list)) };
}

/// Shortcut arrow overlay on .lnk/.url icons (on unless the marker file says off).
static ARROW: AtomicU32 = AtomicU32::new(u32::MAX);
pub(crate) fn desktop_arrow_shown() -> bool {
    let cached = ARROW.load(Relaxed);
    if cached != u32::MAX { return cached != 0; }
    let v = read_desktop_option("desktop-arrow.txt").is_none_or(|s| s != "0");
    ARROW.store(v as u32, Relaxed);
    v
}

pub(super) fn set_desktop_arrow_shown(shown: bool) {
    ARROW.store(shown as u32, Relaxed);
    write_desktop_option("desktop-arrow.txt", if shown { "1" } else { "0" });
    unsafe { desk_alpha::invalidate_wallpaper(ST.with_borrow(|st| st.list)) };
}


/// Broadcast by rust-settings after it writes any desktop-icon option file.
pub(crate) fn changed_msg() -> u32 {
    use std::sync::OnceLock;
    static MSG: OnceLock<u32> = OnceLock::new();
    *MSG.get_or_init(|| unsafe { RegisterWindowMessageW(crate::w("WinRustDeskIconsChanged").as_ptr()) })
}

/// Forget cached render values so the next frame re-reads the option files.
pub(crate) fn reload_caches() {
    ICON_STYLE.store(u32::MAX, Relaxed);
    LABEL_LINES.store(u32::MAX, Relaxed);
    ARROW.store(u32::MAX, Relaxed);
}
