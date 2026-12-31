//! Precision TouchPad settings (batch 2), on the System page after mouse &
//! keyboard. The values are DWORDs under HKCU
//! SOFTWARE\Microsoft\Windows\CurrentVersion\PrecisionTouchPad (Microsoft's
//! touchpad tuning guidelines, verified 2026-12-31): the switches below,
//! CursorSpeed 1..=20 (default 10) and AAPThreshold 0..=4 (default 2, 0 is
//! the most sensitive). Three-/four-finger gesture details stay a labelled
//! entry into Windows Settings (see system_opts.rs); a non-precision pad or
//! a vendor driver may ignore these values, which the row switch then shows
//! as written but the hardware does not follow. Picker writes are read back;
//! switch writes go through Act::Flip, which reports a refused write.

use super::*;

// Op::SysOpt ids: 32 cursor speed picker, 33 sensitivity picker.
pub(crate) const SPEED_ID: u8 = 32;
pub(crate) const SENS_ID: u8 = 33;

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad";

/// The switch values in row order: (value name, on_when, Windows default).
const SWITCHES: [(&str, u32, u32); 8] = [
    ("LeaveOnWithMouse", 1, 1),
    ("TapsEnabled", 1, 1),
    ("TwoFingerTapEnabled", 1, 1),
    ("TapAndDrag", 1, 1),
    ("RightClickZoneEnabled", 1, 1),
    ("PanEnabled", 1, 1),
    ("ZoomEnabled", 1, 1),
    ("ScrollDirection", 1, 0), // 1 = reversed scrolling
];

fn switch_labels() -> Vec<&'static str> {
    vec![
        t!("Не отключать сенсорную панель при подключённой мыши", "Leave touchpad on when a mouse is connected", zh: "连接鼠标时保持触控板开启", tw: "連接滑鼠時保持觸控板開啟", uk: "Не вимикати сенсорну панель, коли підключено мишу"),
        t!("Касание одним пальцем — щелчок", "Tap with a single finger to single-click", zh: "单指轻敲点击", tw: "單指輕敲點選", uk: "Торкання одним пальцем — клік"),
        t!("Касание двумя пальцами — правый щелчок", "Tap with two fingers to right-click", zh: "双指轻敲右键", tw: "雙指輕敲右鍵", uk: "Торкання двома пальцями — правий клік"),
        t!("Двойное касание и перетаскивание — выделение", "Tap twice and drag to multi-select", zh: "轻敲两次拖动多选", tw: "輕敲兩次拖曳多選", uk: "Подвійне торкання й перетягування — виділення"),
        t!("Нажатие в правом нижнем углу — правый щелчок", "Press the lower-right corner to right-click", zh: "按右下角右键", tw: "按右下角右鍵", uk: "Натискання в правому нижньому куті — правий клік"),
        t!("Перетаскивание двумя пальцами — прокрутка", "Drag two fingers to scroll", zh: "双指拖动滚动", tw: "雙指拖曳捲動", uk: "Перетягування двома пальцями — прокручування"),
        t!("Сведение и разведение пальцев — масштаб", "Pinch to zoom", zh: "双指捏合缩放", tw: "雙指捏合縮放", uk: "Зведення й розведення пальців — масштаб"),
        t!("Обратное направление прокрутки", "Reverse scrolling direction", zh: "滚动方向反转", tw: "捲動方向反轉", uk: "Зворотний напрямок прокручування"),
    ]
}

/// CursorSpeed bounds and Windows default.
const SPEED_LO: u32 = 1;
const SPEED_HI: u32 = 20;
const SPEED_DEFAULT: u32 = 10;
/// AAPThreshold default (0 = most sensitive, 4 = least).
const SENS_DEFAULT: u32 = 2;

/// Effective cursor speed: missing means the default, out-of-range is clamped.
pub(crate) fn speed(value: Option<u32>) -> u32 {
    value.unwrap_or(SPEED_DEFAULT).clamp(SPEED_LO, SPEED_HI)
}
/// Picker index of a cursor-speed value.
pub(crate) fn speed_index(value: Option<u32>) -> usize {
    (speed(value) - SPEED_LO) as usize
}
/// Cursor speed for picker entry `i`; None past the offered range.
pub(crate) fn speed_value(i: usize) -> Option<u32> {
    let v = SPEED_LO + u32::try_from(i).ok()?;
    (v <= SPEED_HI).then_some(v)
}

/// Effective sensitivity threshold: missing means the default, clamped 0..=4.
pub(crate) fn sens(value: Option<u32>) -> u32 {
    value.unwrap_or(SENS_DEFAULT).min(4)
}
/// Sensitivity threshold for picker entry `i` (0 = most sensitive).
pub(crate) fn sens_value(i: usize) -> Option<u32> {
    u32::try_from(i).ok().filter(|&v| v <= 4)
}

fn sens_labels() -> Vec<String> {
    vec![
        t!("Самая высокая", "Highest sensitivity", zh: "最高", tw: "最高", uk: "Найвища").into(),
        t!("Высокая", "High sensitivity", zh: "高", tw: "高", uk: "Висока").into(),
        t!("Средняя", "Medium sensitivity", zh: "中", tw: "中", uk: "Середня").into(),
        t!("Низкая", "Low sensitivity", zh: "低", tw: "低", uk: "Низька").into(),
        t!("Самая низкая", "Lowest sensitivity", zh: "最低", tw: "最低", uk: "Найнижча").into(),
    ]
}

fn value(name: &str) -> Option<u32> {
    sys::dword(HKEY_CURRENT_USER, KEY, name)
}
fn speed_text() -> String {
    speed(value("CursorSpeed")).to_string()
}
fn sens_text() -> String {
    sens_labels()[sens(value("AAPThreshold")) as usize].clone()
}

pub(crate) fn choices(id: u8) -> (Vec<String>, Option<usize>) {
    match id {
        SPEED_ID => ((SPEED_LO..=SPEED_HI).map(|n| n.to_string()).collect(), Some(speed_index(value("CursorSpeed")))),
        _ => (sens_labels(), Some(sens(value("AAPThreshold")) as usize)),
    }
}

/// Writes picker entry `i` and reads it back; false when Windows refused.
pub(crate) fn apply(id: u8, i: usize) -> bool {
    let (name, v) = match id {
        SPEED_ID => ("CursorSpeed", speed_value(i)),
        SENS_ID => ("AAPThreshold", sens_value(i)),
        _ => return false,
    };
    let Some(v) = v else { return false };
    sys::set_hkcu_dword(KEY, name, v) && value(name) == Some(v)
}

/// The touchpad rows: eight switches, then cursor speed and sensitivity.
pub(crate) fn rows() -> Vec<Row> {
    let mut rows: Vec<Row> = switch_labels()
        .into_iter()
        .zip(SWITCHES)
        .map(|(label, (name, on_when, default))| toggle_row(label, KEY, name, on_when, default))
        .collect();
    rows.push(Row::Cycle(
        t!("Скорость курсора сенсорной панели", "Touchpad cursor speed", zh: "触控板光标速度", tw: "觸控板游標速度", uk: "Швидкість курсора сенсорної панелі").into(),
        speed_text, Op::SysOpt(SPEED_ID),
    ));
    rows.push(Row::Cycle(
        t!("Чувствительность сенсорной панели", "Touchpad sensitivity", zh: "触控板灵敏度", tw: "觸控板靈敏度", uk: "Чутливість сенсорної панелі").into(),
        sens_text, Op::SysOpt(SENS_ID),
    ));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_table_has_the_documented_names_and_defaults() {
        let names: Vec<&str> = SWITCHES.iter().map(|s| s.0).collect();
        assert_eq!(names, ["LeaveOnWithMouse", "TapsEnabled", "TwoFingerTapEnabled", "TapAndDrag", "RightClickZoneEnabled", "PanEnabled", "ZoomEnabled", "ScrollDirection"]);
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len(), "value names are unique");
        for &(_, on_when, default) in &SWITCHES {
            assert_eq!(on_when, 1);
            assert!(default <= 1);
        }
        // only reversed scrolling is off by default
        assert_eq!(SWITCHES.iter().filter(|s| s.2 == 0).count(), 1);
        assert_eq!(switch_labels().len(), SWITCHES.len());
    }

    #[test]
    fn cursor_speed_range_and_default() {
        assert_eq!(speed(None), 10);
        assert_eq!(speed(Some(1)), 1);
        assert_eq!(speed(Some(20)), 20);
        assert_eq!(speed(Some(0)), 1, "clamped to the documented range");
        assert_eq!(speed(Some(99)), 20);
        assert_eq!(speed_index(None), 9);
        for i in 0..20 {
            assert_eq!(speed_value(i), Some(i as u32 + 1));
            assert_eq!(speed_index(speed_value(i)), i);
        }
        assert_eq!(speed_value(20), None);
        assert_eq!(choices(SPEED_ID).0.len(), 20);
    }

    #[test]
    fn sensitivity_levels_map_zero_to_most_sensitive() {
        assert_eq!(sens(None), 2);
        assert_eq!(sens(Some(0)), 0);
        assert_eq!(sens(Some(4)), 4);
        assert_eq!(sens(Some(9)), 4, "clamped to the documented range");
        for i in 0..5 {
            assert_eq!(sens_value(i), Some(i as u32));
        }
        assert_eq!(sens_value(5), None);
        assert_eq!(sens_labels().len(), 5);
        assert_eq!(choices(SENS_ID).0.len(), 5);
    }

    #[test]
    fn rows_are_eight_switches_then_the_two_pickers() {
        let rows = rows();
        assert_eq!(rows.len(), 10);
        for (row, &(name, on_when, default)) in rows.iter().zip(&SWITCHES) {
            assert!(matches!(row, Row::Toggle { key: KEY, name: n, on_when: o, default: d, .. } if *n == name && *o == on_when && *d == default));
        }
        assert!(matches!(rows[8], Row::Cycle(_, _, Op::SysOpt(SPEED_ID))));
        assert!(matches!(rows[9], Row::Cycle(_, _, Op::SysOpt(SENS_ID))));
        assert!(!apply(99, 0));
        assert!(!apply(SPEED_ID, 20));
        assert!(!apply(SENS_ID, 5));
    }
}
