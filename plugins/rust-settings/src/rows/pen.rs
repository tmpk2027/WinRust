//! Pen & Windows Ink settings (batch 2), on the System page after the
//! touchpad. "Show visual effects" and "Show cursor" are bits of the DWORD
//! PenVisualization under HKCU Control Panel\Cursors (verified 2026-12-31,
//! several sources agree): 35 (0x23) both on — the Windows default —
//! 32 (0x20) cursor only, 3 (0x03) effects only, 0 both off. Toggling one
//! switch keeps the other bit and any unknown bits untouched. The writing
//! hand is the string MenuDropAlignment under HKCU
//! Software\Microsoft\Windows NT\CurrentVersion\Windows: "1" right-handed
//! (menus open to the left, the Windows 11 default), "0" left-handed; it
//! takes effect after signing out and back in, which the hint says. Pen
//! button actions and the pen menu stay a labelled entry into Windows
//! Settings (see system_opts.rs). Writes are read back; a refused write is
//! reported by the caller, never shown as saved.

use super::*;

// Op::SysOpt ids: 35 writing-hand picker, 36 visual effects, 37 cursor.
pub(crate) const HAND_ID: u8 = 35;
pub(crate) const EFFECTS_ID: u8 = 36;
pub(crate) const CURSOR_ID: u8 = 37;

const CURSORS: &str = r"Control Panel\Cursors";
const WINDOWS_KEY: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Windows";

/// PenVisualization bits: effects 0x03, cursor 0x20; both on = 35.
const EFFECTS_BITS: u32 = 0x03;
const CURSOR_BIT: u32 = 0x20;
const DEFAULT: u32 = EFFECTS_BITS | CURSOR_BIT;

/// Effective PenVisualization: a missing value means both on.
pub(crate) fn visualization(value: Option<u32>) -> u32 {
    value.unwrap_or(DEFAULT)
}
/// Whether the visual-effects bits are set.
pub(crate) fn effects_on(value: Option<u32>) -> bool {
    visualization(value) & EFFECTS_BITS == EFFECTS_BITS
}
/// Whether the cursor bit is set.
pub(crate) fn cursor_on(value: Option<u32>) -> bool {
    visualization(value) & CURSOR_BIT != 0
}
/// The value after flipping one switch, keeping every other bit.
pub(crate) fn flipped(value: Option<u32>, id: u8) -> Option<u32> {
    let v = visualization(value);
    match id {
        EFFECTS_ID => Some(if effects_on(value) { v & !EFFECTS_BITS } else { v | EFFECTS_BITS }),
        CURSOR_ID => Some(v ^ CURSOR_BIT),
        _ => None,
    }
}

/// Writing hand from MenuDropAlignment: "0" is left, anything else (and a
/// missing value) is right, the Windows 11 default. Picker index 0 = right.
pub(crate) fn hand_index(value: Option<&str>) -> usize {
    usize::from(value.is_some_and(|v| v.trim() == "0"))
}
/// MenuDropAlignment for picker entry `i`; None past the offered range.
pub(crate) fn hand_value(i: usize) -> Option<&'static str> {
    ["1", "0"].get(i).copied()
}

fn current() -> Option<u32> {
    sys::dword(HKEY_CURRENT_USER, CURSORS, "PenVisualization")
}
fn effects_state() -> Option<bool> {
    Some(effects_on(current()))
}
fn cursor_state() -> Option<bool> {
    Some(cursor_on(current()))
}
fn hand_text() -> String {
    choices().0[choices().1.unwrap_or(0)].clone()
}

pub(crate) fn choices() -> (Vec<String>, Option<usize>) {
    (
        vec![
            t!("Правая рука", "Right hand", zh: "右手", tw: "右手", uk: "Права рука").into(),
            t!("Левая рука", "Left hand", zh: "左手", tw: "左手", uk: "Ліва рука").into(),
        ],
        Some(hand_index(sys::string(HKEY_CURRENT_USER, WINDOWS_KEY, "MenuDropAlignment").as_deref())),
    )
}

/// Writes picker entry `i` and reads it back; false when Windows refused.
pub(crate) fn apply_hand(i: usize) -> bool {
    let Some(v) = hand_value(i) else { return false };
    sys::set_hkcu_string(WINDOWS_KEY, "MenuDropAlignment", v)
        && sys::string(HKEY_CURRENT_USER, WINDOWS_KEY, "MenuDropAlignment").as_deref() == Some(v)
}

/// Flips the effects or cursor switch; false when the write was refused.
pub(crate) fn toggle(id: u8) -> bool {
    let Some(v) = flipped(current(), id) else { return false };
    sys::set_hkcu_dword(CURSORS, "PenVisualization", v) && current() == Some(v)
}

/// The pen rows: writing hand, then the two visualization switches.
pub(crate) fn rows() -> Vec<Row> {
    vec![
        Row::Hint(Box::new(Row::Cycle(
            t!("Какой рукой вы пишете", "Choose which hand you write with", zh: "选择书写用手", tw: "選擇書寫用手", uk: "Якою рукою ви пишете").into(),
            hand_text, Op::SysOpt(HAND_ID),
        )), t!(
            "Смена руки применится после выхода из системы и повторного входа.",
            "A hand change applies after you sign out and back in.",
            zh: "换手后需注销并重新登录才生效。",
            tw: "換手後需登出並重新登入才生效。",
            uk: "Зміна руки застосується після виходу з системи й повторного входу."
        ).into()),
        Row::Switch(
            t!("Показывать визуальные эффекты пера", "Show pen visual effects", zh: "显示笔视觉效果", tw: "顯示手寫筆視覺效果", uk: "Показувати візуальні ефекти пера").into(),
            effects_state, Op::SysOpt(EFFECTS_ID),
        ),
        Row::Switch(
            t!("Показывать курсор пера", "Show pen cursor", zh: "显示笔光标", tw: "顯示手寫筆游標", uk: "Показувати курсор пера").into(),
            cursor_state, Op::SysOpt(CURSOR_ID),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visualization_bits_match_the_documented_values() {
        assert_eq!(visualization(None), 35, "missing means both on");
        assert!(effects_on(None) && cursor_on(None));
        assert!(effects_on(Some(35)) && cursor_on(Some(35)));
        assert!(!effects_on(Some(32)) && cursor_on(Some(32)), "32 = cursor only");
        assert!(effects_on(Some(3)) && !cursor_on(Some(3)), "3 = effects only");
        assert!(!effects_on(Some(0)) && !cursor_on(Some(0)));
        assert!(!effects_on(Some(1)), "half the effects bits is not on");
    }

    #[test]
    fn flipping_one_switch_keeps_the_other_and_unknown_bits() {
        assert_eq!(flipped(None, EFFECTS_ID), Some(32));
        assert_eq!(flipped(None, CURSOR_ID), Some(3));
        assert_eq!(flipped(Some(0), EFFECTS_ID), Some(3));
        assert_eq!(flipped(Some(0), CURSOR_ID), Some(32));
        assert_eq!(flipped(Some(35 | 0x40), EFFECTS_ID), Some(32 | 0x40), "unknown bits stay");
        assert_eq!(flipped(Some(35 | 0x40), CURSOR_ID), Some(3 | 0x40));
        assert_eq!(flipped(None, 99), None);
        // flipping twice returns to the start
        let once = flipped(Some(35), EFFECTS_ID);
        assert_eq!(flipped(once, EFFECTS_ID), Some(35));
    }

    #[test]
    fn writing_hand_maps_zero_to_left_and_defaults_right() {
        assert_eq!(hand_index(None), 0);
        assert_eq!(hand_index(Some("1")), 0);
        assert_eq!(hand_index(Some("0")), 1);
        assert_eq!(hand_index(Some(" 0 ")), 1);
        assert_eq!(hand_index(Some("yes")), 0, "unreadable means the default");
        assert_eq!(hand_value(0), Some("1"));
        assert_eq!(hand_value(1), Some("0"));
        assert_eq!(hand_value(2), None);
        assert_eq!(choices().0.len(), 2);
    }

    #[test]
    fn rows_are_hand_picker_hint_and_two_switches() {
        let rows = rows();
        assert_eq!(rows.len(), 3);
        assert!(matches!(&rows[0], Row::Hint(inner, _) if matches!(**inner, Row::Cycle(_, _, Op::SysOpt(HAND_ID)))));
        assert!(matches!(rows[1], Row::Switch(_, _, Op::SysOpt(EFFECTS_ID))));
        assert!(matches!(rows[2], Row::Switch(_, _, Op::SysOpt(CURSOR_ID))));
        assert!(!apply_hand(2));
        assert!(!toggle(99));
    }
}
