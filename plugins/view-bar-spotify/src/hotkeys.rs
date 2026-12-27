//! Atalhos globais. As combinacoes vivem no registro comum do WinRust (shortcuts.txt, editavel no
//! rust-shortcuts); as linhas antigas hotkey_* do settings.ini migram para la uma vez. Uma combinacao
//! que outro programa ja usa e ignorada e tentada de novo no proximo sync.
use crate::settings;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use windows::Win32::{Foundation::HWND, UI::Input::KeyboardAndMouse::*};
use winrust_common::shortcuts::{self as sc, Action, Shortcut};

/// Ctrl+Alt e o AltGr: em alguns teclados (polones, tcheco...) ele escreve uma letra com esta tecla, e um atalho a bloquearia.
fn types(vk: u32) -> bool {
    unsafe {
        let mut all = vec![HKL::default(); GetKeyboardLayoutList(None).max(0) as usize];
        GetKeyboardLayoutList(Some(&mut all));
        let mut held = [0u8; 256];
        for k in [0x11, 0x12, 0xA2, 0xA5] { held[k] = 0x80 }
        all.iter().any(|l| ToUnicodeEx(vk, 0, &held, &mut [0u16; 8], 4, Some(*l)) != 0)
    }
}

/// O formato antigo do settings.ini ("Ctrl+Alt+Up", "oemplus"...), so para a migracao.
fn parse(text: &str) -> Option<Shortcut> {
    let (mut mods, mut key) = (0, 0);
    for part in text.split('+').map(|p| p.trim().to_lowercase()) {
        match part.as_str() {
            "alt" => mods |= sc::MOD_ALT,
            "ctrl" => mods |= sc::MOD_CONTROL,
            "shift" => mods |= sc::MOD_SHIFT,
            "win" => mods |= sc::MOD_WIN,
            p => key = match p {
                "up" => 0x26, "down" => 0x28, "left" => 0x25, "right" => 0x27, "home" => 0x24, "end" => 0x23,
                "pageup" => 0x21, "pagedown" => 0x22, "insert" => 0x2D, "delete" => 0x2E, "space" => 0x20,
                "add" => 0x6B, "subtract" => 0x6D, "oemplus" => 0xBB, "oemminus" => 0xBD, "oemcomma" => 0xBC, "oemperiod" => 0xBE,
                _ if p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric() => p.to_uppercase().as_bytes()[0] as u32,
                _ => p.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n)).map(|n| 0x6F + n)?,
            },
        }
    }
    (mods != 0 && key != 0).then(|| Shortcut::new(mods, key))
}

const SLOTS: [(i32, Action, &str); 3] = [
    (1, Action::SpotifyToggle, "hotkey_toggle"),
    (2, Action::SpotifyVolumeUp, "hotkey_volume_up"),
    (3, Action::SpotifyVolumeDown, "hotkey_volume_down"),
];

/// Passa as linhas hotkey_* do settings.ini para o shortcuts.txt (uma vez por processo) e apaga as linhas:
/// quem manda a partir dai e o registro. Linha ilegivel vira "desativado", como era (nada era registrado).
fn migrate() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Relaxed) { return }
    for (_, act, name) in SLOTS {
        let Some(old) = settings::text(name) else { continue };
        let want = parse(&old).filter(|s| s.valid_global()).unwrap_or(sc::NONE);
        if sc::get(act) == want || sc::set(act, want).is_ok() {
            settings::set(name, None);
        }
    }
}

/// A combinacao que vale para a acao: a do registro, menos o padrao Ctrl+Alt+S num teclado onde
/// Ctrl+Alt+S escreve uma letra (AltGr) — ai o padrao continua sendo Ctrl+Alt+Home, como antes.
fn effective(act: Action) -> Shortcut {
    let s = sc::get(act);
    if act == Action::SpotifyToggle && s == act.default() {
        static TYPES_S: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *TYPES_S.get_or_init(|| types(b'S' as u32)) {
            return Shortcut::new(sc::MOD_CONTROL | sc::MOD_ALT, 0x24);
        }
    }
    s
}

/// O que o sistema aceitou por slot (nunca so o que foi pedido): uma chamada que falhou fica pendente
/// e o proximo sync tenta de novo, ate o outro programa soltar a tecla.
static APPLIED: [AtomicU32; 3] = [const { AtomicU32::new(u32::MAX) }; 3];

/// 1 = esconder/mostrar, 2 = mais volume, 3 = menos volume. Sem MOD_NOREPEAT: segurar a tecla de
/// volume repete, como antes. A janela principal e message-only e nao recebe o broadcast de mudanca
/// do registro, entao o timer lento chama isto a cada 2 s; sem mudanca, nada e registrado de novo.
pub fn sync(h: HWND) {
    migrate();
    let on = settings::hotkeys();
    for (i, (id, act, _)) in SLOTS.into_iter().enumerate() {
        let want = if on { effective(act) } else { sc::NONE };
        if APPLIED[i].load(Relaxed) == want.pack() { continue }
        unsafe {
            let _ = UnregisterHotKey(Some(h), id);
            let ok = want.is_none() || RegisterHotKey(Some(h), id, HOT_KEY_MODIFIERS(want.mods), want.vk).is_ok();
            if ok { APPLIED[i].store(want.pack(), Relaxed) }
        }
    }
}

/// Registra ja (inicio e o interruptor do menu), sem esperar o timer.
pub fn start(h: HWND) {
    for a in &APPLIED { a.store(u32::MAX, Relaxed) }
    sync(h);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_the_old_ini_format() {
        assert_eq!(parse("Ctrl+Alt+S"), Some(Shortcut::new(sc::MOD_CONTROL | sc::MOD_ALT, 0x53)));
        assert_eq!(parse("ctrl + F5"), Some(Shortcut::new(sc::MOD_CONTROL, 0x74)));
        assert_eq!(parse("Ctrl+Alt+oemplus"), Some(Shortcut::new(sc::MOD_CONTROL | sc::MOD_ALT, 0xBB)));
        assert_eq!(parse("S"), None);
        assert_eq!(parse("Ctrl+Nada"), None);
        // os padroes do registro sao os de antes da migracao
        assert_eq!(Action::SpotifyToggle.default(), parse("Ctrl+Alt+S").unwrap());
        assert_eq!(Action::SpotifyVolumeUp.default(), parse("Ctrl+Alt+Up").unwrap());
        assert_eq!(Action::SpotifyVolumeDown.default(), parse("Ctrl+Alt+Down").unwrap());
    }
}
