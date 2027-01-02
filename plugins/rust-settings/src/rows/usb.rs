//! USB notifications, in the Devices page's input-devices section.
//! Windows keeps both switches as DWORDs under
//! HKCU\Software\Microsoft\Shell\USB (several independent sources
//! agree, verified 2027-01-02): `NotifyOnUsbErrors` is the
//! "connection notifications" switch (notify if there are issues
//! connecting to USB devices) and `NotifyOnWeakCharger` is the
//! "charging slowly over USB" warning. 1 is on, 0 is off, and a
//! missing value is on, the Windows default. These are the same
//! values the Windows Settings USB page writes, so the two stay in
//! step. Each switch writes and reads back before it counts as
//! done. The rest of the native USB page (USB battery saver, USB4
//! hubs) stays a labelled jump to Windows Settings.

use super::*;

// Op::SysOpt ids 48/49: USB connection notifications, slow-charging warning.
pub(crate) const USB_ERRORS_ID: u8 = 48;
pub(crate) const USB_CHARGER_ID: u8 = 49;

const KEY: &str = r"Software\Microsoft\Shell\USB";
const ERRORS: &str = "NotifyOnUsbErrors";
const CHARGER: &str = "NotifyOnWeakCharger";

/// A stored value as a switch state: only an explicit 0 is off;
/// 1, a missing value, or anything else is on (the default).
pub(crate) fn notify_on(value: Option<u32>) -> bool {
    value != Some(0)
}

/// The value to store for a switch state.
pub(crate) fn stored(on: bool) -> u32 {
    u32::from(on)
}

fn value_name(id: u8) -> Option<&'static str> {
    match id {
        USB_ERRORS_ID => Some(ERRORS),
        USB_CHARGER_ID => Some(CHARGER),
        _ => None,
    }
}

fn errors_on() -> Option<bool> {
    Some(notify_on(sys::dword(HKEY_CURRENT_USER, KEY, ERRORS)))
}

fn charger_on() -> Option<bool> {
    Some(notify_on(sys::dword(HKEY_CURRENT_USER, KEY, CHARGER)))
}

/// A switch was clicked: write the opposite state and read it back.
/// Some(message) when it did not happen.
pub(crate) fn toggle(id: u8) -> Option<String> {
    let Some(name) = value_name(id) else {
        return Some(t!("Не удалось изменить уведомления USB.", "Could not change USB notifications.", zh: "无法更改 USB 通知。", tw: "無法變更 USB 通知。", uk: "Не вдалося змінити сповіщення USB.").into());
    };
    let want = !notify_on(sys::dword(HKEY_CURRENT_USER, KEY, name));
    let ok = sys::set_hkcu_dword(KEY, name, stored(want))
        && sys::dword(HKEY_CURRENT_USER, KEY, name) == Some(stored(want));
    (!ok).then(|| t!("Не удалось изменить уведомления USB.", "Could not change USB notifications.", zh: "无法更改 USB 通知。", tw: "無法變更 USB 通知。", uk: "Не вдалося змінити сповіщення USB.").into())
}

/// The USB rows: the two notification switches, then the labelled
/// jump for the rest of the native USB page.
pub(crate) fn rows() -> Vec<Row> {
    vec![
        Row::Hint(Box::new(Row::Switch(
            t!("Уведомлять о проблемах подключения USB-устройств", "Notify if there are issues connecting to USB devices", zh: "USB 设备连接出问题时通知我", tw: "USB 裝置連接出問題時通知我", uk: "Сповіщати про проблеми підключення USB-пристроїв").into(),
            errors_on, Op::SysOpt(USB_ERRORS_ID),
        )), t!(
            "Windows покажет уведомление, если USB-устройство не распознано или подключилось с ошибкой. Выключите, если такие предупреждения только мешают; саму неисправность это не чинит.",
            "Windows shows a notification when a USB device is not recognised or connects with an error. Turn it off if the warnings only get in the way; it does not fix the fault itself.",
            zh: "USB 设备无法识别或连接出错时，Windows 会弹出通知。觉得这类提醒碍事就关掉；关掉通知并不能修好设备本身的故障。",
            tw: "USB 裝置無法辨識或連接出錯時，Windows 會跳出通知。覺得這類提醒礙事就關掉；關掉通知並不能修好裝置本身的故障。",
            uk: "Windows покаже сповіщення, якщо USB-пристрій не розпізнано або він підключився з помилкою. Вимкніть, якщо такі попередження лише заважають; саму несправність це не лагодить."
        ).to_string()),
        Row::Hint(Box::new(Row::Switch(
            t!("Показывать уведомление о медленной зарядке по USB", "Show a notification if this PC is charging slowly over USB", zh: "通过 USB 充电慢时显示通知", tw: "透過 USB 充電慢時顯示通知", uk: "Показувати сповіщення про повільну зарядку через USB").into(),
            charger_on, Op::SysOpt(USB_CHARGER_ID),
        )), t!(
            "Если зарядное устройство или порт слабоваты, Windows предупреждает, что зарядка идёт медленно. Выключите, если предупреждение повторяется, а заряжаетесь вы и так осознанно.",
            "When the charger or port is too weak, Windows warns that charging is slow. Turn it off if the warning keeps coming back and you already know why.",
            zh: "充电器或接口功率不够时，Windows 会提醒充电慢。如果这个提醒反复出现、而你心里有数，就关掉它。",
            tw: "充電器或連接埠功率不夠時，Windows 會提醒充電慢。如果這個提醒反覆出現、而你心裡有數，就關掉它。",
            uk: "Якщо зарядний пристрій або порт заслабкі, Windows попереджає, що зарядка йде повільно. Вимкніть, якщо попередження повторюється, а ви й так знаєте причину."
        ).to_string()),
        Row::Item(
            t!("Другие параметры USB…", "More USB settings…", zh: "更多 USB 设置…", tw: "更多 USB 設定…", uk: "Інші параметри USB…").into(),
            t!("в параметрах Windows", "in Windows Settings", zh: "在 Windows 设置中", tw: "在 Windows 設定中", uk: "у параметрах Windows").into(),
            Cmd::NativeSettings("ms-settings:usb"),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_explicit_zero_turns_notifications_off() {
        assert!(!notify_on(Some(0)));
        assert!(notify_on(Some(1)));
        assert!(notify_on(None));
        assert!(notify_on(Some(2)));
    }

    #[test]
    fn stored_value_round_trips_through_the_state() {
        for on in [true, false] {
            assert_eq!(notify_on(Some(stored(on))), on);
        }
        assert_eq!((stored(true), stored(false)), (1, 0));
    }

    #[test]
    fn each_switch_writes_its_own_value() {
        assert_eq!(value_name(USB_ERRORS_ID), Some("NotifyOnUsbErrors"));
        assert_eq!(value_name(USB_CHARGER_ID), Some("NotifyOnWeakCharger"));
        assert_eq!(value_name(45), None);
    }

    #[test]
    fn rows_are_the_two_switches_then_the_labelled_jump() {
        let rows = rows();
        assert_eq!(rows.len(), 3);
        assert!(matches!(&rows[0], Row::Hint(inner, _) if matches!(**inner, Row::Switch(_, _, Op::SysOpt(USB_ERRORS_ID)))));
        assert!(matches!(&rows[1], Row::Hint(inner, _) if matches!(**inner, Row::Switch(_, _, Op::SysOpt(USB_CHARGER_ID)))));
        assert!(matches!(rows.last(), Some(Row::Item(_, _, Cmd::NativeSettings("ms-settings:usb")))));
    }
}
