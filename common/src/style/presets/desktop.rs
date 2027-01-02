//! The desktop-icon and top-island parts of a layout preset: the same value files the
//! Personalization / Topbar pages write (`desktop-*.txt` in `%APPDATA%\WinRust`, the top
//! island's size ids in `%APPDATA%\topbar-island-*-size.txt`). Capture reads the effective
//! values (the defaults the pages show when a file is absent); apply writes them back and
//! broadcasts so the desktop and the bar re-read at once. Desktop grouping is its on/off
//! switch only: the custom group definitions in `desktop-groups.txt` are never rewritten
//! by a preset, switching only flips the `enabled` line and keeps every other line.
use super::super::{data_dir, write_atomic_bytes};
use std::{
    io,
    path::{Path, PathBuf},
};

pub const DESKTOP_SCALES: [u8; 7] = [60, 75, 85, 100, 115, 125, 150];
pub const DESKTOP_LABELS: [u8; 6] = [70, 85, 100, 115, 125, 150];
pub const DESKTOP_SPACINGS: [u8; 4] = [85, 100, 115, 130];

/// Desktop icons as the Personalization page sets them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DesktopLayout {
    pub scale: u8,
    pub label: u8,
    pub spacing: u8,
    pub icon_style: u8, // 0 classic, 1 glass, 2 minimal
    pub label_lines: u8,
    pub arrow: bool,
    pub groups: bool,
}

impl Default for DesktopLayout {
    fn default() -> DesktopLayout {
        DesktopLayout { scale: 100, label: 100, spacing: 100, icon_style: 0, label_lines: 2, arrow: true, groups: false }
    }
}

/// The top island's resting / expanded size ids (0 = 100%, the topbar's size tables).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct TopIslandSizes {
    pub rest: u8,
    pub panel: u8,
}

fn read_num(dir: &Path, name: &str, allowed: &[u8], fallback: u8) -> u8 {
    std::fs::read_to_string(dir.join(name))
        .ok()
        .and_then(|s| s.trim().parse::<u8>().ok())
        .filter(|v| allowed.contains(v))
        .unwrap_or(fallback)
}

fn groups_on_in(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("desktop-groups.txt"))
        .is_ok_and(|s| s.lines().any(|l| l.trim_end_matches('\r') == "enabled\t1"))
}

pub(super) fn capture_desktop_in(dir: &Path) -> DesktopLayout {
    let d = DesktopLayout::default();
    DesktopLayout {
        scale: read_num(dir, "desktop-scale.txt", &DESKTOP_SCALES, d.scale),
        label: read_num(dir, "desktop-label-size.txt", &DESKTOP_LABELS, d.label),
        spacing: read_num(dir, "desktop-spacing.txt", &DESKTOP_SPACINGS, d.spacing),
        icon_style: read_num(dir, "desktop-icon-style.txt", &[0, 1, 2], d.icon_style),
        label_lines: read_num(dir, "desktop-label-lines.txt", &[1, 2, 3], d.label_lines),
        arrow: std::fs::read_to_string(dir.join("desktop-arrow.txt")).map_or(true, |s| s.trim() != "0"),
        groups: groups_on_in(dir),
    }
}

/// `desktop-groups.txt` with its `enabled` line set to `on`, every other line kept verbatim.
pub(super) fn groups_text(old: &str, on: bool) -> String {
    let mut lines: Vec<&str> = old.lines().map(|l| l.trim_end_matches('\r')).filter(|l| !l.starts_with("enabled\t")).collect();
    lines.insert(0, if on { "enabled\t1" } else { "enabled\t0" });
    lines.join("\n") + "\n"
}

pub(super) fn apply_desktop_in(dir: &Path, d: &DesktopLayout) -> io::Result<()> {
    let num = |name: &str, v: u8| write_atomic_bytes(&dir.join(name), v.to_string().as_bytes());
    num("desktop-scale.txt", d.scale)?;
    num("desktop-label-size.txt", d.label)?;
    num("desktop-spacing.txt", d.spacing)?;
    num("desktop-icon-style.txt", d.icon_style)?;
    num("desktop-label-lines.txt", d.label_lines)?;
    num("desktop-arrow.txt", u8::from(d.arrow))?;
    // A groups file that exists but cannot be read must not be replaced by a bare enabled
    // line: that would throw the custom group definitions away.
    let groups = dir.join("desktop-groups.txt");
    let old = super::super::read_or_missing(&groups)?;
    write_atomic_bytes(&groups, groups_text(&old, d.groups).as_bytes())
}

fn top_size_in(dir: &Path, name: &str) -> u8 {
    read_num(dir, name, &[0, 1, 2, 3, 4, 5, 6, 7], 0)
}

pub(super) fn capture_top_in(dir: &Path) -> TopIslandSizes {
    TopIslandSizes {
        rest: top_size_in(dir, "topbar-island-capsule-size.txt"),
        panel: top_size_in(dir, "topbar-island-panel-size.txt"),
    }
}

pub(super) fn apply_top_in(dir: &Path, t: &TopIslandSizes) -> io::Result<()> {
    // 0 is the default and is written as no file, exactly like the Topbar page writes it.
    let one = |name: &str, v: u8| -> io::Result<()> {
        let f = dir.join(name);
        if v == 0 {
            match std::fs::remove_file(&f) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        } else {
            write_atomic_bytes(&f, v.to_string().as_bytes())
        }
    };
    one("topbar-island-capsule-size.txt", t.rest)?;
    one("topbar-island-panel-size.txt", t.panel)
}

fn appdata() -> io::Result<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "APPDATA"))
}

fn winrust_dir() -> io::Result<PathBuf> {
    data_dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "APPDATA"))
}

pub(super) fn capture_desktop() -> io::Result<DesktopLayout> {
    Ok(capture_desktop_in(&winrust_dir()?))
}

pub(super) fn capture_top() -> io::Result<TopIslandSizes> {
    Ok(capture_top_in(&appdata()?))
}

pub(super) fn apply_desktop(d: &DesktopLayout) -> io::Result<()> {
    apply_desktop_in(&winrust_dir()?, d)?;
    broadcast_named("WinRustDeskIconsChanged");
    Ok(())
}

pub(super) fn apply_top(t: &TopIslandSizes) -> io::Result<()> {
    apply_top_in(&appdata()?, t)?;
    // The bar re-reads its option files on this message (hint 0: nothing to preview).
    broadcast_named("WinRustReloadBarOpts");
    Ok(())
}

fn broadcast_named(name: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, PostMessageW, RegisterWindowMessageW};
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let msg = RegisterWindowMessageW(wide.as_ptr());
        if msg != 0 {
            PostMessageW(HWND_BROADCAST, msg, 0, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wr_preset_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn desktop_round_trip_keeps_custom_groups() {
        let dir = temp_dir("desktop");
        std::fs::write(dir.join("desktop-groups.txt"), "enabled\t0\ngroup\tApps\texe,lnk\nfolder\tWork\n").unwrap();
        let want = DesktopLayout { scale: 115, label: 85, spacing: 130, icon_style: 1, label_lines: 3, arrow: false, groups: true };
        apply_desktop_in(&dir, &want).unwrap();
        assert_eq!(capture_desktop_in(&dir), want);
        let groups = std::fs::read_to_string(dir.join("desktop-groups.txt")).unwrap();
        assert!(groups.contains("group\tApps\texe,lnk") && groups.contains("folder\tWork"), "{groups}");
        // switching grouping off keeps the definitions too
        apply_desktop_in(&dir, &DesktopLayout { groups: false, ..want }).unwrap();
        assert!(!capture_desktop_in(&dir).groups);
        assert!(std::fs::read_to_string(dir.join("desktop-groups.txt")).unwrap().contains("group\tApps"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn desktop_defaults_and_top_zero_is_no_file() {
        let dir = temp_dir("defaults");
        assert_eq!(capture_desktop_in(&dir), DesktopLayout::default());
        assert_eq!(capture_top_in(&dir), TopIslandSizes::default());
        apply_top_in(&dir, &TopIslandSizes { rest: 7, panel: 2 }).unwrap();
        assert_eq!(capture_top_in(&dir), TopIslandSizes { rest: 7, panel: 2 });
        apply_top_in(&dir, &TopIslandSizes::default()).unwrap();
        assert_eq!(capture_top_in(&dir), TopIslandSizes::default());
        assert!(!dir.join("topbar-island-capsule-size.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn groups_text_only_flips_enabled() {
        assert_eq!(groups_text("", true), "enabled\t1\n");
        assert_eq!(groups_text("group\tA\texe\n", false), "enabled\t0\ngroup\tA\texe\n");
        assert_eq!(groups_text("enabled\t1\ngroup\tA\texe\r\n", false), "enabled\t0\ngroup\tA\texe\n");
    }
}
