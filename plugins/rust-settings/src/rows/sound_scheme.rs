//! Sound scheme (batch 3), at the end of the Sound page. Windows stores the
//! active scheme name as the default value of HKCU\AppEvents\Schemes
//! (".Default" or ".None" for the two built-in schemes) and the sound of
//! every program event as the default value of
//! HKCU\AppEvents\Schemes\Apps\<app>\<event>\.Current, with the factory
//! assignment kept beside it under .Default (verified 2026-12-31, several
//! sources agree). Applying a scheme therefore rewrites every event's
//! .Current — cleared for "No Sounds", restored from .Default for
//! "Windows Default" — and only then names the scheme; writing the name
//! alone would leave the old sounds playing. Every write is read back, a
//! refused write is reported by the caller, and the scheme name is left
//! unchanged when any event could not be written. Switching replaces
//! per-event custom sounds, which the hint says; editing one event's sound
//! stays a labelled entry into the classic Windows Sound dialog.

use super::*;

// Op::SysOpt id 38: the sound-scheme picker.
pub(crate) const SCHEME_ID: u8 = 38;

const SCHEMES: &str = r"AppEvents\Schemes";
const APPS: &str = r"AppEvents\Schemes\Apps";

/// Picker entry -> scheme name; None past the offered range.
pub(crate) fn scheme_name(i: usize) -> Option<&'static str> {
    [".Default", ".None"].get(i).copied()
}
/// The picker entry of the active scheme; None for a custom scheme or a
/// missing name, which the picker then shows without a current entry.
pub(crate) fn scheme_index(value: Option<&str>) -> Option<usize> {
    match value.map(str::trim) {
        Some(".Default") => Some(0),
        Some(".None") => Some(1),
        _ => None,
    }
}
/// What one event's .Current becomes under picker entry `i`: nothing for
/// "No Sounds", the factory assignment (possibly none) for the default.
pub(crate) fn target_for(factory: Option<&str>, i: usize) -> Option<String> {
    match i {
        0 => Some(factory.unwrap_or_default().to_string()),
        1 => Some(String::new()),
        _ => None,
    }
}

fn current_name() -> Option<String> {
    sys::string_raw(HKEY_CURRENT_USER, SCHEMES, "")
}
fn scheme_text() -> String {
    match current_name().as_deref().map(str::trim) {
        Some(".Default") | None => {
            t!("Windows по умолчанию", "Windows Default", zh: "Windows 默认", tw: "Windows 預設", uk: "Windows за замовчуванням").into()
        }
        Some(".None") => t!("Без звука", "No Sounds", zh: "无声", tw: "無聲", uk: "Без звуку").into(),
        Some(other) => tf!(
            "своя схема ({})", "custom scheme ({})", zh: "自定义方案（{}）", tw: "自訂配置（{}）", uk: "власна схема ({})",
            other
        ),
    }
}

pub(crate) fn choices() -> (Vec<String>, Option<usize>) {
    (
        vec![
            t!("Windows по умолчанию", "Windows Default", zh: "Windows 默认", tw: "Windows 預設", uk: "Windows за замовчуванням").into(),
            t!("Без звука", "No Sounds", zh: "无声", tw: "無聲", uk: "Без звуку").into(),
        ],
        scheme_index(current_name().as_deref()),
    )
}

/// Applies picker entry `i` to every program event and reads each write
/// back; false when anything was refused (the scheme name is then left as
/// it was, so the page does not claim a scheme that is not in effect).
pub(crate) fn apply(i: usize) -> bool {
    let Some(name) = scheme_name(i) else { return false };
    let mut events = 0usize;
    let mut ok = true;
    for app in sys::subkeys(HKEY_CURRENT_USER, APPS) {
        for event in sys::subkeys(HKEY_CURRENT_USER, &format!(r"{APPS}\{app}")) {
            let base = format!(r"{APPS}\{app}\{event}");
            let factory = sys::string_raw(HKEY_CURRENT_USER, &format!(r"{base}\.Default"), "");
            let Some(target) = target_for(factory.as_deref(), i) else { return false };
            let current = format!(r"{base}\.Current");
            // an empty target deletes the value (set_hkcu_string); a path
            // with %variables% keeps the expandable type Windows uses
            let written = if target.is_empty() {
                sys::set_hkcu_string(&current, "", "")
            } else {
                sys::set_hkcu_typed_string(&current, "", &target, target.contains('%'))
            };
            let back = sys::string_raw(HKEY_CURRENT_USER, &current, "").unwrap_or_default();
            ok &= written && back == target;
            events += 1;
        }
    }
    // no events found means the scheme store is not where Windows keeps
    // it; do not claim success for a name-only write
    ok && events > 0
        && sys::set_hkcu_string(SCHEMES, "", name)
        && current_name().as_deref() == Some(name)
}

/// The sound-scheme section: the picker, then the per-event jump.
pub(crate) fn rows() -> Vec<Row> {
    vec![
        Row::Header(t!("Схема звуков", "Sound scheme", zh: "声音方案", tw: "音效配置", uk: "Схема звуків").into()),
        Row::Hint(Box::new(Row::Cycle(
            t!("Схема звуков Windows", "Windows sound scheme", zh: "Windows 声音方案", tw: "Windows 音效配置", uk: "Схема звуків Windows").into(),
            scheme_text, Op::SysOpt(SCHEME_ID),
        )), t!(
            "Переключение заменяет звуки отдельных событий: «Без звука» убирает все, «Windows по умолчанию» возвращает заводские.",
            "Switching replaces per-event sounds: \"No Sounds\" clears them all, \"Windows Default\" restores the factory ones.",
            zh: "切换会替换逐个事件的声音：“无声”清除全部，“Windows 默认”恢复出厂声音。",
            tw: "切換會取代逐個事件的音效：「無聲」清除全部，「Windows 預設」還原出廠音效。",
            uk: "Перемикання замінює звуки окремих подій: «Без звуку» прибирає всі, «Windows за замовчуванням» повертає заводські."
        ).into()),
        Row::Item(
            t!("Звук каждого события…", "Sound for each event…", zh: "逐个事件的声音…", tw: "逐個事件的音效…", uk: "Звук кожної події…").into(),
            t!("в классическом диалоге звука Windows", "in the classic Windows Sound dialog", zh: "在 Windows 经典声音对话框中", tw: "在 Windows 經典音效對話方塊中", uk: "у класичному діалозі звуку Windows").into(),
            Cmd::SysTool("sounds"),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_names_and_index_round_trip() {
        assert_eq!(scheme_name(0), Some(".Default"));
        assert_eq!(scheme_name(1), Some(".None"));
        assert_eq!(scheme_name(2), None);
        assert_eq!(scheme_index(Some(".Default")), Some(0));
        assert_eq!(scheme_index(Some(" .None ")), Some(1));
        assert_eq!(scheme_index(Some(".MyScheme")), None, "custom has no picker entry");
        assert_eq!(scheme_index(None), None);
        assert_eq!(choices().0.len(), 2);
    }

    #[test]
    fn no_sounds_clears_and_default_restores_the_factory_sound() {
        let factory = Some(r"%SystemRoot%\media\Windows Notify.wav");
        assert_eq!(target_for(factory, 1).as_deref(), Some(""));
        assert_eq!(target_for(factory, 0).as_deref(), factory);
        assert_eq!(target_for(None, 0).as_deref(), Some(""), "no factory sound stays silent");
        assert_eq!(target_for(factory, 2), None);
    }

    #[test]
    fn rows_are_header_picker_hint_and_event_jump() {
        let rows = rows();
        assert_eq!(rows.len(), 3);
        assert!(matches!(rows[0], Row::Header(_)));
        assert!(matches!(&rows[1], Row::Hint(inner, _) if matches!(**inner, Row::Cycle(_, _, Op::SysOpt(SCHEME_ID)))));
        assert!(matches!(&rows[2], Row::Item(_, _, Cmd::SysTool("sounds"))));
        assert!(!apply(2));
    }
}
