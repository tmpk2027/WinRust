//! Mouse wheel scrolling on the System page: lines per notch (1..=100) or one screen
//! at a time, the same choice Windows Settings offers. Stored as the WheelScrollLines
//! string under HKCU\Control Panel\Desktop (-1 = one screen) and applied at once
//! through SPI_SETWHEELSCROLLLINES, then read back.

use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETWHEELSCROLLLINES, SystemParametersInfoW,
};

const DESKTOP: &str = r"Control Panel\Desktop";

/// WheelScrollLines as Windows stores it: -1 = one screen at a time, 1..=100 lines,
/// 0 = the wheel does not scroll (only set by hand); missing/garbled means the default 3.
pub(crate) fn wheel_lines(value: Option<&str>) -> i32 {
    value.and_then(|v| v.trim().parse::<i32>().ok()).filter(|v| (-1..=100).contains(v)).unwrap_or(3)
}

/// The picker entry for a wheel value: entry 0 is one screen, entry n is n lines;
/// 0 (wheel off, set by hand) is not offered, so it has no current entry.
pub(crate) fn wheel_index(lines: i32) -> Option<usize> {
    match lines {
        -1 => Some(0),
        1..=100 => Some(lines as usize),
        _ => None,
    }
}

fn current() -> i32 {
    wheel_lines(sys::string(HKEY_CURRENT_USER, DESKTOP, "WheelScrollLines").as_deref())
}

fn page_text() -> String {
    t!("один экран", "One screen at a time", zh: "一次滚动一屏", tw: "一次捲動一屏", uk: "один екран").into()
}

fn text() -> String {
    match current() {
        -1 => page_text(),
        n => n.to_string(),
    }
}

pub(crate) fn row() -> Row {
    Row::Cycle(
        t!("Строк при прокрутке колесом мыши", "Lines scrolled by the mouse wheel", zh: "鼠标滚轮每次滚动的行数", tw: "滑鼠滾輪每次捲動的行數", uk: "Рядків під час прокручування колесом миші").into(),
        text,
        Op::SysOpt(44),
    )
}

pub(crate) fn choices() -> (Vec<String>, Option<usize>) {
    let mut items = vec![page_text()];
    items.extend((1..=100).map(|n| n.to_string()));
    (items, wheel_index(current()))
}

/// Applies picker entry `i` (0 = one screen, n = n lines); Ok only when the
/// value was written, applied, and read back as chosen. On failure the old
/// registry value goes back (Err(true)); Err(false): rollback failed too.
pub(crate) fn apply(i: usize) -> Result<(), bool> {
    let lines: i32 = if i == 0 { -1 } else { i as i32 };
    // WHEEL_PAGESCROLL (UINT_MAX) is how SPI says one screen at a time
    let spi_lines = if lines < 0 { u32::MAX } else { lines as u32 };
    let old = sys::string(HKEY_CURRENT_USER, DESKTOP, "WheelScrollLines");
    let ok = sys::set_hkcu_string(DESKTOP, "WheelScrollLines", &lines.to_string())
        && unsafe {
            SystemParametersInfoW(SPI_SETWHEELSCROLLLINES, spi_lines, null_mut(), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) != 0
        }
        && current() == lines;
    if ok {
        return Ok(());
    }
    let restored = match &old {
        Some(v) => sys::set_hkcu_string(DESKTOP, "WheelScrollLines", v) && sys::string(HKEY_CURRENT_USER, DESKTOP, "WheelScrollLines").as_deref() == Some(v.as_str()),
        None => sys::delete_hkcu_value(DESKTOP, "WheelScrollLines") && sys::string(HKEY_CURRENT_USER, DESKTOP, "WheelScrollLines").is_none(),
    };
    Err(restored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_lines_parse_the_windows_values() {
        assert_eq!(wheel_lines(None), 3);
        assert_eq!(wheel_lines(Some("3")), 3);
        assert_eq!(wheel_lines(Some("-1")), -1);
        assert_eq!(wheel_lines(Some("0")), 0);
        assert_eq!(wheel_lines(Some("100")), 100);
        assert_eq!(wheel_lines(Some("101")), 3);
        assert_eq!(wheel_lines(Some("many")), 3);
    }

    #[test]
    fn wheel_index_maps_entries_to_values() {
        assert_eq!(wheel_index(-1), Some(0));
        assert_eq!(wheel_index(1), Some(1));
        assert_eq!(wheel_index(100), Some(100));
        assert_eq!(wheel_index(0), None);
        assert_eq!(choices().0.len(), 101);
    }
}
