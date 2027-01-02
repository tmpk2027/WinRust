//! Mouse wheel scrolling on the System page: lines per notch (1..=100) or one screen
//! at a time, the same choice Windows Settings offers, plus characters per horizontal
//! notch (1..=100, the classic Mouse dialog's Wheel tab). Stored as the
//! WheelScrollLines / WheelScrollChars strings under HKCU\Control Panel\Desktop
//! (-1 = one screen) and applied at once through SPI_SETWHEELSCROLLLINES /
//! SPI_SETWHEELSCROLLCHARS, then read back.

use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETWHEELSCROLLCHARS, SPI_SETWHEELSCROLLCHARS,
    SPI_SETWHEELSCROLLLINES, SystemParametersInfoW,
};

const DESKTOP: &str = r"Control Panel\Desktop";

/// WheelScrollLines as Windows stores it: -1 = one screen at a time, 1..=100 lines,
/// 0 = the wheel does not scroll (only set by hand); missing/garbled means the default 3.
pub(crate) fn wheel_lines(value: Option<&str>) -> i32 {
    value.and_then(|v| v.trim().parse::<i32>().ok()).filter(|v| (-1..=100).contains(v)).unwrap_or(3)
}

/// WheelScrollChars as Windows stores it: 1..=100 characters per horizontal notch,
/// 0 = no horizontal scrolling (only set by hand); missing/garbled means the default 3.
/// There is no one-screen value here, so -1 is garbled, not a choice.
pub(crate) fn wheel_chars(value: Option<&str>) -> i32 {
    value.and_then(|v| v.trim().parse::<i32>().ok()).filter(|v| (0..=100).contains(v)).unwrap_or(3)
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

/// The picker entry for a horizontal value: entry n-1 is n characters;
/// 0 (horizontal scrolling off, set by hand) is not offered, so no current entry.
pub(crate) fn chars_index(chars: i32) -> Option<usize> {
    (1..=100).contains(&chars).then(|| (chars - 1) as usize)
}

fn current() -> i32 {
    wheel_lines(sys::string(HKEY_CURRENT_USER, DESKTOP, "WheelScrollLines").as_deref())
}

fn current_chars() -> i32 {
    wheel_chars(sys::string(HKEY_CURRENT_USER, DESKTOP, "WheelScrollChars").as_deref())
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

fn chars_text() -> String {
    current_chars().to_string()
}

pub(crate) fn row() -> Row {
    Row::Cycle(
        t!("Строк при прокрутке колесом мыши", "Lines scrolled by the mouse wheel", zh: "鼠标滚轮每次滚动的行数", tw: "滑鼠滾輪每次捲動的行數", uk: "Рядків під час прокручування колесом миші").into(),
        text,
        Op::SysOpt(44),
    )
}

pub(crate) fn chars_row() -> Row {
    Row::Cycle(
        t!("Знаков при горизонтальной прокрутке колеса", "Characters scrolled by horizontal wheel tilt", zh: "横向滚轮每次滚动的字符数", tw: "橫向滾輪每次捲動的字元數", uk: "Знаків під час горизонтального прокручування колеса").into(),
        chars_text,
        Op::SysOpt(47),
    )
}

pub(crate) fn choices() -> (Vec<String>, Option<usize>) {
    let mut items = vec![page_text()];
    items.extend((1..=100).map(|n| n.to_string()));
    (items, wheel_index(current()))
}

pub(crate) fn chars_choices() -> (Vec<String>, Option<usize>) {
    ((1..=100).map(|n| n.to_string()).collect(), chars_index(current_chars()))
}

/// Writes one wheel value, applies it live, and reads it back; Ok only when all
/// three agree. On failure the old registry value goes back (Err(true));
/// Err(false): rollback failed too. `live` checks the applied system parameter.
fn apply_value(name: &str, value: i32, spi_action: u32, spi_value: u32, live: impl FnOnce() -> bool) -> Result<(), bool> {
    let old = sys::string(HKEY_CURRENT_USER, DESKTOP, name);
    let ok = sys::set_hkcu_string(DESKTOP, name, &value.to_string())
        && unsafe { SystemParametersInfoW(spi_action, spi_value, null_mut(), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) != 0 }
        && sys::string(HKEY_CURRENT_USER, DESKTOP, name).as_deref() == Some(value.to_string().as_str())
        && live();
    if ok {
        return Ok(());
    }
    let restored = match &old {
        Some(v) => sys::set_hkcu_string(DESKTOP, name, v) && sys::string(HKEY_CURRENT_USER, DESKTOP, name).as_deref() == Some(v.as_str()),
        None => sys::delete_hkcu_value(DESKTOP, name) && sys::string(HKEY_CURRENT_USER, DESKTOP, name).is_none(),
    };
    Err(restored)
}

/// Applies picker entry `i` (0 = one screen, n = n lines).
pub(crate) fn apply(i: usize) -> Result<(), bool> {
    let lines: i32 = if i == 0 { -1 } else { i as i32 };
    // WHEEL_PAGESCROLL (UINT_MAX) is how SPI says one screen at a time
    let spi_lines = if lines < 0 { u32::MAX } else { lines as u32 };
    apply_value("WheelScrollLines", lines, SPI_SETWHEELSCROLLLINES, spi_lines, || current() == lines)
}

/// Applies picker entry `i` (n characters is entry n-1); the live system
/// parameter is read back too, so a write Windows refused live is not success.
pub(crate) fn apply_chars(i: usize) -> Result<(), bool> {
    let chars = i as i32 + 1;
    apply_value("WheelScrollChars", chars, SPI_SETWHEELSCROLLCHARS, chars as u32, || {
        let mut v = 0u32;
        current_chars() == chars
            && unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLCHARS, 0, &mut v as *mut u32 as _, 0) != 0 }
            && v == chars as u32
    })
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

    #[test]
    fn wheel_chars_parse_the_windows_values() {
        assert_eq!(wheel_chars(None), 3);
        assert_eq!(wheel_chars(Some("3")), 3);
        assert_eq!(wheel_chars(Some("0")), 0);
        assert_eq!(wheel_chars(Some("100")), 100);
        assert_eq!(wheel_chars(Some("-1")), 3); // no one-screen value horizontally
        assert_eq!(wheel_chars(Some("101")), 3);
        assert_eq!(wheel_chars(Some("many")), 3);
    }

    #[test]
    fn chars_index_maps_entries_to_values() {
        assert_eq!(chars_index(1), Some(0));
        assert_eq!(chars_index(3), Some(2));
        assert_eq!(chars_index(100), Some(99));
        assert_eq!(chars_index(0), None);
        assert_eq!(chars_choices().0.len(), 100);
    }
}
