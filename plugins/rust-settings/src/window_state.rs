//! Where the Settings window was when it closed, kept per user so reopening lands in the same place
//! (it used to re-centre every time). A saved place no monitor shows any more (display unplugged, RDP)
//! is ignored instead of stranding the window off screen.

use std::path::PathBuf;
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect},
    UI::WindowsAndMessaging::{GetWindowPlacement, IsIconic, IsZoomed, WINDOWPLACEMENT},
};

fn path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("WinRust").join("rust-settings-window.txt"))
}

/// "x y w h zoomed", logical sanity only; whether a monitor shows it is `on_screen`'s call.
fn parse(s: &str) -> Option<(i32, i32, i32, i32, bool)> {
    let mut it = s.split_whitespace();
    let n = |it: &mut std::str::SplitWhitespace<'_>| it.next()?.parse::<i32>().ok();
    let (x, y, w, h) = (n(&mut it)?, n(&mut it)?, n(&mut it)?, n(&mut it)?);
    let zoomed = it.next() == Some("1");
    (w >= 320 && h >= 240 && w <= 16384 && h <= 16384).then_some((x, y, w, h, zoomed))
}

fn on_screen(x: i32, y: i32, w: i32, h: i32) -> bool {
    // the title strip has to be grabbable: some of the top 48 px on a monitor
    let r = RECT { left: x, top: y, right: x + w, bottom: y + 48.min(h) };
    unsafe { !MonitorFromRect(&r, MONITOR_DEFAULTTONULL).is_null() }
}

/// The saved place for `CreateWindowExW`, when there is one and a monitor still shows it.
pub(crate) fn saved() -> Option<(i32, i32, i32, i32, bool)> {
    parse(&std::fs::read_to_string(path()?).ok()?).filter(|&(x, y, w, h, _)| on_screen(x, y, w, h))
}

/// Saves the window's normal (unmaximized) place and whether it is maximized; a minimized window
/// keeps the place it had before, so closing from the taskbar does not lose it.
pub(crate) fn save(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd) != 0 {
            return;
        }
        let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
        wp.length = size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(hwnd, &mut wp) == 0 {
            return;
        }
        let r = wp.rcNormalPosition;
        let Some(p) = path() else { return };
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(p, format!("{} {} {} {} {}", r.left, r.top, r.right - r.left, r.bottom - r.top, IsZoomed(hwnd) as u8));
    }
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn a_saved_place_must_be_sane() {
        assert_eq!(parse("100 80 1010 740 0"), Some((100, 80, 1010, 740, false)));
        assert_eq!(parse("-1920 0 900 700 1"), Some((-1920, 0, 900, 700, true)));
        assert_eq!(parse("0 0 10 10 0"), None);
        assert_eq!(parse("junk"), None);
        assert_eq!(parse(""), None);
    }
}
