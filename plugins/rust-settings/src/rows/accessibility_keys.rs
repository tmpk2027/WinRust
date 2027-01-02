//! Sticky Keys, Toggle Keys and Filter Keys, in the System page's
//! Accessibility section. Windows keeps each switch as the `Flags`
//! string under HKCU\Control Panel\Accessibility\<StickyKeys|
//! ToggleKeys|Keyboard Response>: bit 0x1 is the feature itself,
//! 0x4 is its keyboard shortcut, and the rest are options (confirm
//! dialog, sounds, indicator, …) the defaults 510 / 62 / 126 carry.
//! Only the feature bit is flipped; every other bit, the shortcut
//! included, stays exactly as it was. A missing or unparsable
//! `Flags` is unknown, not a guessed default: the switch is drawn
//! unavailable and a click says nothing was changed. A write counts
//! only when the registry reads back and the live system parameter
//! (SPI_SETSTICKYKEYS / SPI_SETTOGGLEKEYS / SPI_SETFILTERKEYS)
//! agrees; when SPI refuses, the old registry value goes back and
//! that is said out loud, never shown as saved.

use super::*;
use windows_sys::Win32::UI::Accessibility::{FILTERKEYS, STICKYKEYS, TOGGLEKEYS};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETFILTERKEYS, SPI_GETSTICKYKEYS,
    SPI_GETTOGGLEKEYS, SPI_SETFILTERKEYS, SPI_SETSTICKYKEYS, SPI_SETTOGGLEKEYS,
    SystemParametersInfoW,
};

// Op::SysOpt ids 50/51/52: Sticky Keys, Toggle Keys, Filter Keys.
pub(crate) const STICKY_ID: u8 = 50;
pub(crate) const TOGGLE_ID: u8 = 51;
pub(crate) const FILTER_ID: u8 = 52;

const ON_BIT: u32 = 0x1; // the feature itself; 0x4 is its shortcut, kept as-is

/// One feature: its registry subkey, the Windows default `Flags`
/// (documentation only — a missing value is unknown, never this),
/// and the SPI get/set actions.
struct Feature {
    key: &'static str,
    get: u32,
    set: u32,
}

fn feature(id: u8) -> Option<Feature> {
    match id {
        STICKY_ID => Some(Feature { key: r"Control Panel\Accessibility\StickyKeys", get: SPI_GETSTICKYKEYS, set: SPI_SETSTICKYKEYS }),
        TOGGLE_ID => Some(Feature { key: r"Control Panel\Accessibility\ToggleKeys", get: SPI_GETTOGGLEKEYS, set: SPI_SETTOGGLEKEYS }),
        FILTER_ID => Some(Feature { key: r"Control Panel\Accessibility\Keyboard Response", get: SPI_GETFILTERKEYS, set: SPI_SETFILTERKEYS }),
        _ => None,
    }
}

/// A stored `Flags` string as a number; None when missing or not a
/// plain non-negative decimal, so the state is unknown, not guessed.
pub(crate) fn parse_flags(value: Option<&str>) -> Option<u32> {
    let v = value?.trim();
    if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    v.parse().ok()
}

/// The switch state in a `Flags` number: the feature bit alone.
pub(crate) fn flags_on(flags: u32) -> bool {
    flags & ON_BIT != 0
}

/// `flags` with only the feature bit set to `on`; the shortcut bit
/// and every option bit are preserved exactly.
pub(crate) fn flipped(flags: u32, on: bool) -> u32 {
    if on { flags | ON_BIT } else { flags & !ON_BIT }
}

fn stored(id: u8) -> Option<u32> {
    let f = feature(id)?;
    parse_flags(sys::string(HKEY_CURRENT_USER, f.key, "Flags").as_deref())
}

fn sticky_on() -> Option<bool> { stored(STICKY_ID).map(flags_on) }
fn toggle_on() -> Option<bool> { stored(TOGGLE_ID).map(flags_on) }
fn filter_on() -> Option<bool> { stored(FILTER_ID).map(flags_on) }

/// The live feature bit from SPI_GET*, None when Windows will not say.
fn live_on(f: &Feature) -> Option<bool> {
    // FILTERKEYS is the largest of the three structs; the others are
    // its first two fields, so one buffer serves every get.
    let mut k = FILTERKEYS { cbSize: size_of::<FILTERKEYS>() as u32, dwFlags: 0, iWaitMSec: 0, iDelayMSec: 0, iRepeatMSec: 0, iBounceMSec: 0 };
    let size = if f.get == SPI_GETFILTERKEYS { size_of::<FILTERKEYS>() } else { size_of::<STICKYKEYS>() } as u32;
    k.cbSize = size;
    let ok = unsafe { SystemParametersInfoW(f.get, size, &mut k as *mut FILTERKEYS as _, 0) != 0 };
    ok.then(|| flags_on(k.dwFlags))
}

/// Applies `flags` live through SPI_SET*, keeping Filter Keys'
/// timings as Windows currently has them; false when refused or
/// the live bit does not read back as asked.
fn apply_live(f: &Feature, flags: u32) -> bool {
    let mut k = FILTERKEYS { cbSize: size_of::<FILTERKEYS>() as u32, dwFlags: flags, iWaitMSec: 0, iDelayMSec: 0, iRepeatMSec: 0, iBounceMSec: 0 };
    let size = if f.set == SPI_SETFILTERKEYS {
        // timings first: a zeroed struct would wipe the user's delays
        if unsafe { SystemParametersInfoW(SPI_GETFILTERKEYS, k.cbSize, &mut k as *mut FILTERKEYS as _, 0) } == 0 {
            return false;
        }
        k.dwFlags = flags;
        size_of::<FILTERKEYS>()
    } else {
        size_of::<TOGGLEKEYS>() // STICKYKEYS is the same two fields
    } as u32;
    k.cbSize = size;
    (unsafe { SystemParametersInfoW(f.set, size, &mut k as *mut FILTERKEYS as _, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) } != 0)
        && live_on(f) == Some(flags_on(flags))
}

fn unknown() -> String {
    t!("Состояние этой возможности прочитать не удалось, поэтому ничего не изменено: проверьте её в параметрах Windows", "This feature's state could not be read, so nothing was changed: check it in Windows Settings", zh: "读不到这项功能当前的状态，所以没有做任何修改：请在 Windows 设置里检查它", tw: "讀不到這項功能目前的狀態，所以沒有做任何修改：請在 Windows 設定裡檢查它", uk: "Стан цієї можливості прочитати не вдалося, тому нічого не змінено: перевірте її в параметрах Windows").into()
}

fn failed(rolled: bool) -> String {
    if rolled {
        t!("Не удалось изменить эту возможность: прежнее значение возвращено", "Could not change this feature: the previous value is back", zh: "这项功能修改失败：已恢复原来的值", tw: "這項功能修改失敗：已恢復原來的值", uk: "Не вдалося змінити цю можливість: попереднє значення повернуто").into()
    } else {
        t!("Не удалось изменить эту возможность, и вернуть прежнее значение тоже не вышло: проверьте её в параметрах Windows", "Could not change this feature, and restoring the previous value failed too: check it in Windows Settings", zh: "这项功能修改失败，恢复原来的值也没成功：请在 Windows 设置里检查它", tw: "這項功能修改失敗，恢復原來的值也沒成功：請在 Windows 設定裡檢查它", uk: "Не вдалося змінити цю можливість, і повернути попереднє значення теж не вийшло: перевірте її в параметрах Windows").into()
    }
}

/// A switch was clicked: flip only the feature bit in the registry,
/// read it back, apply it live, and verify the live bit. Any refusal
/// puts the old registry value back (and re-applies it live when the
/// live side may have moved). Some(message) when it did not happen.
pub(crate) fn toggle(id: u8) -> Option<String> {
    let Some(f) = feature(id) else { return Some(unknown()) };
    let Some(old) = stored(id) else { return Some(unknown()) };
    let new = flipped(old, !flags_on(old));
    let wrote = sys::set_hkcu_string(f.key, "Flags", &new.to_string())
        && stored(id) == Some(new);
    if wrote && apply_live(&f, new) && stored(id).is_some_and(|v| flags_on(v) == flags_on(new)) {
        return None;
    }
    // roll the registry back; the live side is re-applied too, in case
    // SPI moved it before the read-back disagreed
    let reg_back = sys::set_hkcu_string(f.key, "Flags", &old.to_string()) && stored(id) == Some(old);
    let live_back = live_on(&f) == Some(flags_on(old)) || apply_live(&f, old);
    Some(failed(reg_back && live_back))
}

/// The three keyboard switches, for the Accessibility section.
pub(crate) fn rows() -> Vec<Row> {
    vec![
        Row::Hint(Box::new(Row::Switch(
            t!("Залипание клавиш", "Sticky Keys", zh: "粘滞键", tw: "相黏鍵", uk: "Залипання клавіш").into(),
            sticky_on, Op::SysOpt(STICKY_ID),
        )), t!(
            "Ctrl, Alt, Shift и Win можно нажимать по одной, а не держать вместе с другой клавишей. Настройка сочетания клавиш (пять нажатий Shift) при этом не меняется.",
            "Ctrl, Alt, Shift and Win can be pressed one at a time instead of held together with another key. The shortcut setting (pressing Shift five times) is not changed by this switch.",
            zh: "Ctrl、Alt、Shift 和 Win 可以一个一个按，不用和别的键一起按住。快捷键设置（连按五次 Shift）不会被这个开关改动。",
            tw: "Ctrl、Alt、Shift 和 Win 可以一個一個按，不用和別的鍵一起按住。快速鍵設定（連按五次 Shift）不會被這個開關改動。",
            uk: "Ctrl, Alt, Shift і Win можна натискати по одній, а не тримати разом з іншою клавішею. Налаштування сполучення клавіш (п'ять натискань Shift) при цьому не змінюється."
        ).to_string()),
        Row::Hint(Box::new(Row::Switch(
            t!("Озвучивание переключений", "Toggle Keys", zh: "切换键", tw: "切換鍵", uk: "Озвучування перемикань").into(),
            toggle_on, Op::SysOpt(TOGGLE_ID),
        )), t!(
            "При включении и выключении Caps Lock, Num Lock и Scroll Lock звучит сигнал. Настройка сочетания клавиш (удержание Num Lock) при этом не меняется.",
            "A tone plays when Caps Lock, Num Lock or Scroll Lock is turned on or off. The shortcut setting (holding Num Lock) is not changed by this switch.",
            zh: "打开或关闭 Caps Lock、Num Lock、Scroll Lock 时会响一声。快捷键设置（按住 Num Lock）不会被这个开关改动。",
            tw: "開啟或關閉 Caps Lock、Num Lock、Scroll Lock 時會響一聲。快速鍵設定（按住 Num Lock）不會被這個開關改動。",
            uk: "Під час увімкнення та вимкнення Caps Lock, Num Lock і Scroll Lock лунає сигнал. Налаштування сполучення клавіш (утримання Num Lock) при цьому не змінюється."
        ).to_string()),
        Row::Hint(Box::new(Row::Switch(
            t!("Фильтрация ввода", "Filter Keys", zh: "筛选键", tw: "篩選鍵", uk: "Фільтрування введення").into(),
            filter_on, Op::SysOpt(FILTER_ID),
        )), t!(
            "Короткие и повторные нажатия игнорируются, а скорость повтора замедляется; задержки остаются теми, что уже настроены. Настройка сочетания клавиш (удержание правого Shift) при этом не меняется.",
            "Brief and repeated keystrokes are ignored and the repeat rate slows down; the delays stay as already set. The shortcut setting (holding the right Shift) is not changed by this switch.",
            zh: "短促和重复的按键会被忽略，重复速度也会变慢；已有的延迟设置保持不变。快捷键设置（按住右 Shift）不会被这个开关改动。",
            tw: "短促和重複的按鍵會被忽略，重複速度也會變慢；已有的延遲設定保持不變。快速鍵設定（按住右 Shift）不會被這個開關改動。",
            uk: "Короткі та повторні натискання ігноруються, а швидкість повтору сповільнюється; затримки залишаються тими, що вже налаштовано. Налаштування сполучення клавіш (утримання правого Shift) при цьому не змінюється."
        ).to_string()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_parse_only_plain_decimals() {
        assert_eq!(parse_flags(Some("510")), Some(510));
        assert_eq!(parse_flags(Some(" 62 ")), Some(62));
        assert_eq!(parse_flags(Some("0")), Some(0));
        assert_eq!(parse_flags(None), None);
        assert_eq!(parse_flags(Some("")), None);
        assert_eq!(parse_flags(Some("-1")), None);
        assert_eq!(parse_flags(Some("0x1FE")), None);
        assert_eq!(parse_flags(Some("many")), None);
        assert_eq!(parse_flags(Some("99999999999")), None);
    }

    #[test]
    fn flipping_preserves_every_other_bit() {
        // the Windows defaults, feature off, shortcut (0x4) on
        for def in [510, 62, 126] {
            assert!(!flags_on(def));
            let on = flipped(def, true);
            assert_eq!(on, def | 1);
            assert!(flags_on(on));
            assert_eq!(flipped(on, false), def);
            assert_eq!(on & !1, def & !1, "shortcut and options untouched");
        }
        // already on / off is a no-op, latched high bits survive
        assert_eq!(flipped(511, true), 511);
        assert_eq!(flipped(510, false), 510);
        assert_eq!(flipped(510 | (1 << 28), true), 511 | (1 << 28));
    }

    #[test]
    fn each_switch_is_its_own_feature() {
        assert_eq!(feature(STICKY_ID).map(|f| f.key), Some(r"Control Panel\Accessibility\StickyKeys"));
        assert_eq!(feature(TOGGLE_ID).map(|f| f.key), Some(r"Control Panel\Accessibility\ToggleKeys"));
        assert_eq!(feature(FILTER_ID).map(|f| f.key), Some(r"Control Panel\Accessibility\Keyboard Response"));
        assert!(feature(49).is_none() && feature(53).is_none());
        let rows = rows();
        assert_eq!(rows.len(), 3);
        for (row, id) in rows.iter().zip([STICKY_ID, TOGGLE_ID, FILTER_ID]) {
            assert!(matches!(row, Row::Hint(inner, _) if matches!(**inner, Row::Switch(_, _, Op::SysOpt(x)) if x == id)));
        }
    }
}
