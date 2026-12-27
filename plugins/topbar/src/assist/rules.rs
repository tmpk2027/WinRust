//! Pure parsing and matching for text expansion (`expand.txt`) and key remapping (`remap.txt`).
//! No Win32 calls here: the hook reads the parsed tables from the cache in `super`, so a broken
//! rule file only disables its own feature and never stalls the keyboard hook.

use winrust_common::shortcuts::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, Shortcut};

pub(super) const MAX_ABBREV: usize = 32; // characters; the typed buffer never grows past this
pub(super) const MAX_EXPANSION: usize = 2000;
pub(super) const MAX_RULES: usize = 500;
pub(super) const BUFFER_TIMEOUT_MS: u32 = 5000; // a pause longer than this forgets the half-typed abbreviation

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct ExpandRules {
    pub(super) rules: Vec<(String, String)>, // (abbreviation, expansion), first line wins on a duplicate
    pub(super) rejected: usize,              // malformed or unsafe lines, shown in the settings hint
}

/// One `abbrev=expansion` per line; `#` comments and blank lines are skipped. The abbreviation may
/// not contain whitespace (space and punctuation are what trigger it) and the expansion may use
/// `{date}` / `{time}`, filled in when it fires.
pub(super) fn parse_expand(text: &str) -> ExpandRules {
    let mut out = ExpandRules::default();
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{FEFF}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parsed = line.split_once('=').and_then(|(a, e)| {
            let (a, e) = (a.trim(), e.trim());
            let ok = !a.is_empty()
                && a.chars().count() <= MAX_ABBREV
                && !a.chars().any(char::is_whitespace)
                && !e.is_empty()
                && e.chars().count() <= MAX_EXPANSION
                && out.rules.len() < MAX_RULES
                && !out.rules.iter().any(|(x, _)| x == a);
            ok.then(|| (a.to_string(), e.to_string()))
        });
        match parsed {
            Some(rule) => out.rules.push(rule),
            None => out.rejected += 1,
        }
    }
    out
}

/// The expansion for exactly what was typed, with the typed case carried over: `ADDR` shouts the
/// whole expansion, `Addr` capitalises its first letter, anything else is verbatim. Returns the
/// abbreviation length in characters (the backspaces to send) and the text to type instead.
pub(super) fn match_expand(rules: &ExpandRules, typed: &str) -> Option<(usize, String)> {
    let (_, expansion) = rules.rules.iter().find(|(a, _)| a.eq_ignore_ascii_case(typed))?;
    let letters: Vec<char> = typed.chars().filter(|c| c.is_alphabetic()).collect();
    let text = if letters.len() > 1 && letters.iter().all(|c| c.is_uppercase()) {
        expansion.to_uppercase()
    } else if letters.first().is_some_and(|c| c.is_uppercase()) && letters[1..].iter().all(|c| !c.is_uppercase()) {
        let mut cs = expansion.chars();
        cs.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + cs.as_str())
    } else {
        expansion.clone()
    };
    Some((typed.chars().count(), text))
}

/// Space ends a word; these punctuation marks also fire an abbreviation typed just before them
/// (and are typed after the expansion, so `addr.` becomes the address plus its full stop).
pub(super) fn is_trigger(c: char) -> bool {
    c == ' ' || matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '"' | '\'' | '。' | '，' | '；' | '：' | '！' | '？' | '、')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Remap {
    pub(super) src: u32,          // the physical key that is swallowed
    pub(super) mods: u32,         // MOD_* bits held for the target (never Win)
    pub(super) vk: Option<u32>,   // None = the target is a lone modifier to hold (CapsLock=Ctrl)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct RemapRules {
    pub(super) rules: Vec<Remap>,
    pub(super) rejected: usize,
}

impl RemapRules {
    pub(super) fn get(&self, vk: u32) -> Option<Remap> {
        self.rules.iter().find(|r| r.src == vk).copied()
    }
}

/// Keys that may never be mapped away: losing Ctrl/Alt/Shift/Win can lock the user out of every
/// shortcut (and of turning this feature off), so a rule naming one as its source is rejected.
fn protected_source(vk: u32) -> bool {
    matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

/// A key name as written in `remap.txt`: the shortcut registry's names plus the lock and modifier
/// keys it does not carry. `None` for anything unknown.
fn key_vk(name: &str) -> Option<u32> {
    let n = name.trim().to_ascii_lowercase().replace([' ', '_', '-'], "");
    let vk = match n.as_str() {
        "capslock" | "caps" => 0x14,
        "numlock" => 0x90,
        "scrolllock" | "scroll" => 0x91,
        "pause" => 0x13,
        "ctrl" | "control" => 0x11,
        "lctrl" | "lcontrol" => 0xA2,
        "rctrl" | "rcontrol" => 0xA3,
        "alt" => 0x12,
        "lalt" => 0xA4,
        "ralt" | "altgr" => 0xA5,
        "shift" => 0x10,
        "lshift" => 0xA0,
        "rshift" => 0xA1,
        "win" | "lwin" | "meta" | "super" => 0x5B,
        "rwin" => 0x5C,
        "esc" | "escape" => 0x1B,
        "enter" | "return" => 0x0D,
        "space" => 0x20,
        "tab" => 0x09,
        "backspace" | "bksp" => 0x08,
        "delete" | "del" => 0x2E,
        "insert" | "ins" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "pgup" | "pageup" => 0x21,
        "pgdn" | "pagedown" => 0x22,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "prtsc" | "printscreen" => 0x2C,
        "apps" | "menu" => 0x5D,
        _ => return Shortcut::parse(name.trim(), false).filter(|s| s.mods == 0).map(|s| s.vk),
    };
    Some(vk)
}

/// The target side: a lone key, a lone modifier to hold, or a chord (`Ctrl+C`). A Win chord is
/// rejected: synthetic Win opens Start and cannot be told apart from the real key afterwards.
fn parse_target(text: &str) -> Option<(u32, Option<u32>)> {
    let text = text.trim();
    if let Some(vk) = key_vk(text) {
        return Some(match vk {
            0x11 | 0xA2 | 0xA3 => (MOD_CONTROL, None),
            0x12 | 0xA4 | 0xA5 => (MOD_ALT, None),
            0x10 | 0xA0 | 0xA1 => (MOD_SHIFT, None),
            0x5B | 0x5C => return None,
            _ => (0, Some(vk)),
        });
    }
    let s = Shortcut::parse(text, false)?;
    (s.mods & MOD_WIN == 0 && !protected_source(s.vk)).then_some((s.mods, Some(s.vk)))
}

/// One `Source=Target` per line (`CapsLock=Esc`, `F9=Ctrl+C`). Rejected, and counted: unknown key
/// names, a protected source, a Win target, a key mapped onto itself, a duplicate source, and a
/// plain target that is itself remapped (injected keys are skipped by the hook, so a chain would
/// silently stop halfway instead of doing what the file says).
pub(super) fn parse_remap(text: &str) -> RemapRules {
    let mut out = RemapRules::default();
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{FEFF}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parsed = line.split_once('=').and_then(|(a, b)| {
            let src = key_vk(a)?;
            let (mods, vk) = parse_target(b)?;
            let ok = !protected_source(src)
                && out.rules.len() < MAX_RULES
                && !out.rules.iter().any(|r| r.src == src)
                && !(mods == 0 && vk == Some(src));
            ok.then_some(Remap { src, mods, vk })
        });
        match parsed {
            Some(rule) => out.rules.push(rule),
            None => out.rejected += 1,
        }
    }
    // a chain (A=B while B=C) is refused as a whole, whichever line came first: neither hop
    // is kept, so the rejected count covers both lines instead of half-applying the chain
    let sources: Vec<u32> = out.rules.iter().map(|r| r.src).collect();
    let plain_targets: Vec<u32> = out
        .rules
        .iter()
        .filter(|r| r.mods == 0)
        .filter_map(|r| r.vk)
        .collect();
    let before = out.rules.len();
    out.rules.retain(|r| {
        !(r.mods == 0 && r.vk.is_some_and(|v| sources.contains(&v)))
            && !plain_targets.contains(&r.src)
    });
    out.rejected += before - out.rules.len();
    out
}

/// The modifier virtual keys a remap holds, in press order (released in reverse).
pub(super) fn mod_vks(mods: u32) -> Vec<u16> {
    [(MOD_CONTROL, 0x11), (MOD_ALT, 0x12), (MOD_SHIFT, 0x10)]
        .into_iter()
        .filter(|(m, _)| mods & m != 0)
        .map(|(_, vk)| vk)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_parses_comments_duplicates_and_junk() {
        let r = parse_expand("# note\naddr=1 Main Street\n;sig=Best regards\naddr=other\nno equals\n=empty\nsp ace=x\nempty=\n");
        assert_eq!(r.rules, [("addr".into(), "1 Main Street".into()), (";sig".into(), "Best regards".into())]);
        assert_eq!(r.rejected, 5);
    }

    #[test]
    fn expand_match_carries_case_and_counts_characters() {
        let r = parse_expand("addr=main street\n");
        assert_eq!(match_expand(&r, "addr"), Some((4, "main street".into())));
        assert_eq!(match_expand(&r, "Addr"), Some((4, "Main street".into())));
        assert_eq!(match_expand(&r, "ADDR"), Some((4, "MAIN STREET".into())));
        assert_eq!(match_expand(&r, "add"), None);
        assert!(is_trigger(' ') && is_trigger('.') && is_trigger('。') && !is_trigger('a'));
    }

    #[test]
    fn remap_parses_single_chord_and_lone_modifier() {
        let r = parse_remap("CapsLock=Esc\nF9=Ctrl+C\nCapsLock=Tab\n");
        assert_eq!(r.rules.len(), 2);
        assert_eq!(r.get(0x14), Some(Remap { src: 0x14, mods: 0, vk: Some(0x1B) }));
        assert_eq!(r.get(0x78), Some(Remap { src: 0x78, mods: MOD_CONTROL, vk: Some(0x43) }));
        assert_eq!(r.rejected, 1, "the duplicate source");
        let hold = parse_remap("CapsLock=Ctrl\n");
        assert_eq!(hold.get(0x14), Some(Remap { src: 0x14, mods: MOD_CONTROL, vk: None }));
    }

    #[test]
    fn remap_rejects_lockout_and_chains() {
        // every modifier mapped away, Win on either side, itself, unknown names, and A=B with B=C
        let r = parse_remap("Ctrl=A\nAlt=B\nShift=C\nWin=D\nF9=Win+E\nF8=F8\nF7=Nope\nA=B\nB=C\n");
        assert!(r.rules.is_empty(), "{r:?}");
        assert_eq!(r.rejected, 9);
        assert_eq!(mod_vks(MOD_CONTROL | MOD_SHIFT), [0x11, 0x10]);
    }
}
