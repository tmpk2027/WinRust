//! Date & time, on the System page before the developer section.
//! Windows keeps "Set time zone automatically" as the start type of
//! the `tzautoupdate` service: the DWORD `Start` under
//! HKLM\SYSTEM\CurrentControlSet\Services\tzautoupdate, 3 (manual,
//! the service may run) is on and 4 (disabled) is off (Microsoft
//! Learn and several other sources agree, verified 2027-01-02).
//! Any other value, or a missing one, is not guessed at: the switch
//! is drawn disabled, the hint says the state is unknown, and a
//! click says so instead of flipping a state nobody read. The value
//! lives in HKLM, so a click asks for administrator rights by
//! default through `admin_opts` (one UAC prompt), and the result is
//! read back before it is shown as done. Automatic time zone only
//! takes effect while Windows location is on; this switch never
//! changes the location setting behind the user's back. The current
//! time zone is shown read-only from `TimeZoneKeyName` under
//! HKLM\SYSTEM\CurrentControlSet\Control\TimeZoneInformation, with
//! a missing or blank name said as unknown, never invented.
//! Changing the time zone or the system time by hand stays a
//! labelled jump to Windows Settings (`ms-settings:dateandtime`).

use super::*;

// Op::SysOpt id 46: set time zone automatically.
pub(crate) const AUTO_TZ_ID: u8 = 46;

pub(crate) const KEY: &str = r"SYSTEM\CurrentControlSet\Services\tzautoupdate";
const ZONE_KEY: &str = r"SYSTEM\CurrentControlSet\Control\TimeZoneInformation";

/// A stored `Start` as a switch state: 3 is on, 4 is off, anything
/// else (or a missing value) is unknown, not a guessed default.
pub(crate) fn auto_tz_state(value: Option<u32>) -> Option<bool> {
    match value {
        Some(3) => Some(true),
        Some(4) => Some(false),
        _ => None,
    }
}

/// The `Start` value to store for a switch state; the elevated
/// helper only ever writes these two (see admin_opts).
pub(crate) fn stored(on: bool) -> u32 {
    if on { 3 } else { 4 }
}

fn state() -> Option<bool> {
    auto_tz_state(sys::dword(HKEY_LOCAL_MACHINE, KEY, "Start"))
}

/// The current time zone name as shown: a missing or blank
/// `TimeZoneKeyName` is unknown, never invented.
pub(crate) fn zone_name(value: Option<&str>) -> String {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) => v.to_string(),
        None => t!("неизвестно", "unknown", zh: "未知", tw: "未知", uk: "невідомо").into(),
    }
}

fn zone_text() -> String {
    zone_name(sys::string(HKEY_LOCAL_MACHINE, ZONE_KEY, "TimeZoneKeyName").as_deref())
}

/// The switch was clicked: administrator rights by default (one UAC
/// prompt), written and read back. Some(message) when it did not
/// happen — including an unreadable current state, which is named
/// instead of flipped blind.
pub(crate) fn toggle() -> Option<String> {
    match state() {
        Some(on) => super::admin_opts::auto_timezone(!on),
        None => Some(t!(
            "Состояние автоматического часового пояса неизвестно (значение Start службы tzautoupdate не 3 и не 4, или его нет): настройка не изменена.",
            "The automatic time zone state is unknown (the tzautoupdate service Start value is neither 3 nor 4, or is missing): the setting was not changed.",
            zh: "自动设置时区的当前状态未知（tzautoupdate 服务的 Start 值既不是 3 也不是 4，或不存在）：设置没有修改。",
            tw: "自動設定時區的目前狀態未知（tzautoupdate 服務的 Start 值既不是 3 也不是 4，或不存在）：設定沒有修改。",
            uk: "Стан автоматичного часового поясу невідомий (значення Start служби tzautoupdate не 3 і не 4, або його немає): налаштування не змінено."
        ).into()),
    }
}

/// The date & time section: the automatic time zone switch, the
/// current time zone read-only, then the labelled jump for changing
/// the time zone or the system time by hand.
pub(crate) fn rows() -> Vec<Row> {
    let hint = t!(
        "Windows сама определяет часовой пояс по расположению. Это работает, только пока расположение Windows включено; этот переключатель расположение не трогает. Нажмите — Windows спросит права администратора.",
        "Windows works out the time zone from your location. That only takes effect while Windows location is on; this switch does not touch the location setting. Clicking asks for administrator rights.",
        zh: "Windows 会根据位置自动确定时区。只有 Windows 定位开着时才真正生效；这个开关不会偷偷改定位。点击会请求管理员权限。",
        tw: "Windows 會根據位置自動確定時區。只有 Windows 定位開著時才真正生效；這個開關不會偷偷改定位。點選會請求系統管理員權限。",
        uk: "Windows сама визначає часовий пояс за розташуванням. Це працює, лише поки розташування Windows увімкнено; цей перемикач розташування не чіпає. Натискання запитає права адміністратора."
    ).to_string();
    let hint = if state().is_none() {
        format!("{hint} {}", t!(
            "Сейчас состояние неизвестно: значение Start службы tzautoupdate не 3 и не 4, или его нет, поэтому переключатель недоступен.",
            "The state is currently unknown: the tzautoupdate service Start value is neither 3 nor 4, or is missing, so the switch is unavailable.",
            zh: "现在状态未知：tzautoupdate 服务的 Start 值既不是 3 也不是 4，或不存在，所以开关不可用。",
            tw: "現在狀態未知：tzautoupdate 服務的 Start 值既不是 3 也不是 4，或不存在，所以開關不可用。",
            uk: "Зараз стан невідомий: значення Start служби tzautoupdate не 3 і не 4, або його немає, тому перемикач недоступний."
        ))
    } else {
        hint
    };
    vec![
        Row::Header(t!("Дата и время", "Date & time", zh: "日期和时间", tw: "日期與時間", uk: "Дата та час").into()),
        Row::Hint(Box::new(Row::Switch(
            t!("Автоматически определять часовой пояс", "Set time zone automatically", zh: "自动设置时区", tw: "自動設定時區", uk: "Автоматично визначати часовий пояс").into(),
            state, Op::SysOpt(AUTO_TZ_ID),
        )), hint),
        Row::Cycle(
            t!("Текущий часовой пояс", "Current time zone", zh: "当前时区", tw: "目前時區", uk: "Поточний часовий пояс").into(),
            zone_text, Op::Nop,
        ),
        Row::Item(
            t!("Изменить часовой пояс или время вручную…", "Change the time zone or time by hand…", zh: "手动更改时区或系统时间…", tw: "手動變更時區或系統時間…", uk: "Змінити часовий пояс або час вручну…").into(),
            t!("в параметрах Windows", "in Windows Settings", zh: "在 Windows 设置中", tw: "在 Windows 設定中", uk: "у параметрах Windows").into(),
            Cmd::NativeSettings("ms-settings:dateandtime"),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_three_and_four_are_a_known_state() {
        assert_eq!(auto_tz_state(Some(3)), Some(true));
        assert_eq!(auto_tz_state(Some(4)), Some(false));
        assert_eq!(auto_tz_state(Some(2)), None, "automatic start is not the documented on");
        assert_eq!(auto_tz_state(Some(0)), None);
        assert_eq!(auto_tz_state(Some(1)), None);
        assert_eq!(auto_tz_state(None), None, "missing is unknown, not a default");
    }

    #[test]
    fn stored_value_round_trips_through_the_state() {
        for on in [true, false] {
            assert_eq!(auto_tz_state(Some(stored(on))), Some(on));
        }
        assert_eq!((stored(true), stored(false)), (3, 4));
    }

    #[test]
    fn a_missing_or_blank_zone_name_is_unknown_not_invented() {
        assert_eq!(zone_name(Some("China Standard Time")), "China Standard Time");
        assert_eq!(zone_name(Some("  China Standard Time  ")), "China Standard Time");
        assert_eq!(zone_name(Some("")), "неизвестно");
        assert_eq!(zone_name(Some("   ")), "неизвестно");
        assert_eq!(zone_name(None), "неизвестно");
    }

    #[test]
    fn rows_are_header_switch_zone_then_the_jump() {
        let rows = rows();
        assert_eq!(rows.len(), 4);
        assert!(matches!(rows[0], Row::Header(_)));
        assert!(matches!(&rows[1], Row::Hint(inner, _) if matches!(**inner, Row::Switch(_, _, Op::SysOpt(AUTO_TZ_ID)))));
        assert_eq!(AUTO_TZ_ID, 46);
        assert!(matches!(rows[2], Row::Cycle(_, _, Op::Nop)), "the zone is read-only");
        assert!(matches!(rows.last(), Some(Row::Item(_, _, Cmd::NativeSettings("ms-settings:dateandtime")))));
    }
}
