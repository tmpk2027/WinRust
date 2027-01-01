//! AutoPlay, in the Devices page's input-devices section. Windows
//! keeps the master switch as the DWORD `DisableAutoplay` under
//! HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers
//! (Microsoft's settings reference and several other sources agree,
//! verified 2027-01-01): 1 turns AutoPlay off for all media and
//! devices, 0 or a missing value is on, the Windows default. This is
//! the same value the Windows Settings "Use AutoPlay for all media
//! and devices" switch writes, so the two stay in step. The switch
//! writes and reads back before it counts as done. The per-media
//! default actions (removable drive, memory card, ...) stay a
//! labelled jump to Windows Settings: they are a long list of
//! handler choices Windows owns, not one value.

use super::*;

// Op::SysOpt id 45: AutoPlay for all media and devices.
pub(crate) const AUTOPLAY_ID: u8 = 45;

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers";
const VALUE: &str = "DisableAutoplay";

/// A stored `DisableAutoplay` as a switch state: only an explicit 1
/// is off; 0, a missing value, or anything else is on (the default).
pub(crate) fn autoplay_on(value: Option<u32>) -> bool {
    value != Some(1)
}

/// The value to store for a switch state.
pub(crate) fn stored(on: bool) -> u32 {
    u32::from(!on)
}

fn state() -> Option<bool> {
    Some(autoplay_on(sys::dword(HKEY_CURRENT_USER, KEY, VALUE)))
}

/// The switch was clicked: write the opposite state and read it back;
/// true only when the stored value really is the new state.
pub(crate) fn toggle() -> bool {
    let want = !state().unwrap_or(true);
    sys::set_hkcu_dword(KEY, VALUE, stored(want))
        && sys::dword(HKEY_CURRENT_USER, KEY, VALUE) == Some(stored(want))
}

/// The AutoPlay rows: the master switch, then the labelled jump for
/// the per-media default actions.
pub(crate) fn rows() -> Vec<Row> {
    vec![
        Row::Hint(Box::new(Row::Switch(
            t!("Для всех носителей и устройств использовать автозапуск", "Use AutoPlay for all media and devices", zh: "对所有媒体和设备使用自动播放", tw: "對所有媒體和裝置使用自動播放", uk: "Використовувати автозапуск для всіх носіїв і пристроїв").into(),
            state, Op::SysOpt(AUTOPLAY_ID),
        )), t!(
            "Когда вставляете диск или подключаете устройство, Windows предлагает действие или выполняет выбранное ниже. Выключите, если не хотите, чтобы съёмные носители что-то запускали сами.",
            "When you insert a disc or plug in a device, Windows offers an action or does the one chosen below. Turn it off if you do not want removable media to start anything by itself.",
            zh: "插入光盘或连接设备时，Windows 会提示选择操作，或直接执行下面选定的默认动作。不想让移动介质自己启动任何东西就关掉它。",
            tw: "插入光碟或連接裝置時，Windows 會提示選擇操作，或直接執行下面選定的預設動作。不想讓卸除式媒體自己啟動任何東西就關掉它。",
            uk: "Коли вставляєте диск або підключаєте пристрій, Windows пропонує дію або виконує вибрану нижче. Вимкніть, якщо не хочете, щоб знімні носії щось запускали самі."
        ).into()),
        Row::Item(
            t!("Действия автозапуска по умолчанию…", "AutoPlay default actions…", zh: "自动播放默认动作…", tw: "自動播放預設動作…", uk: "Дії автозапуску за замовчуванням…").into(),
            t!("в параметрах Windows", "in Windows Settings", zh: "在 Windows 设置中", tw: "在 Windows 設定中", uk: "у параметрах Windows").into(),
            Cmd::NativeSettings("ms-settings:autoplay"),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_explicit_one_turns_autoplay_off() {
        assert!(!autoplay_on(Some(1)));
        assert!(autoplay_on(Some(0)));
        assert!(autoplay_on(None));
        assert!(autoplay_on(Some(2)));
    }

    #[test]
    fn stored_value_round_trips_through_the_state() {
        for on in [true, false] {
            assert_eq!(autoplay_on(Some(stored(on))), on);
        }
        assert_eq!((stored(true), stored(false)), (0, 1));
    }

    #[test]
    fn rows_are_the_switch_then_the_labelled_jump() {
        let rows = rows();
        assert_eq!(rows.len(), 2);
        assert!(matches!(&rows[0], Row::Hint(inner, _) if matches!(**inner, Row::Switch(_, _, Op::SysOpt(AUTOPLAY_ID)))));
        assert!(matches!(rows.last(), Some(Row::Item(_, _, Cmd::NativeSettings("ms-settings:autoplay")))));
    }
}
