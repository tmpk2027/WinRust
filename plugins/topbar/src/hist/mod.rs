//! Clipboard history (Alt+V, DeskBox; Win+V still works while Explorer is down, #171): the bar listens
//! to the clipboard and keeps the last texts, images and copied files; typing in the panel searches
//! them, pictures included by their offline-OCR words (see `ocr.rs`); category tabs
//! (all / texts / pictures / files / colours, `classify.rs`) filter the cards, by click,
//! Ctrl+Tab, or Left/Right. The panel is Windows 11-style
//! with multi-line text cards, image previews, file cards, pin/unpin,
//! individual remove, and clear all (preserving pinned and protected entries) — removed cards land in a trash view first (see `trash.rs`) and can be restored from there; Ctrl+1..9 pastes one of the
//! first nine cards straight away. Pinned texts are written to `%APPDATA%\topbar-clip-pins.txt` (JSON, capped,
//! see `persist.rs`) so they survive a restart; everything else — pinned images included — stays in memory only,
//! and copies a password manager marks as private are not kept.
use std::{
    cell::{Cell, RefCell},
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::{Mutex, atomic::{AtomicBool, AtomicIsize, Ordering}},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub(super) const MAX: usize = 25;
pub(super) const CF_DIB: u32 = 8;
pub(super) const CF_UNICODETEXT: u32 = 13;
pub(super) const CF_HDROP: u32 = 15;
pub(super) const MAX_RAW_IMAGE_BYTES: usize = 128 * 1024 * 1024; // as copied: a 4K screen is 32 MB, two are 64
pub(super) const MAX_IMAGE_BYTES: usize = 24 * 1024 * 1024; // as kept: packed
pub(super) const MAX_TOTAL_IMAGE_BYTES: usize = 32 * 1024 * 1024; // as kept: packed
pub(super) const MAX_TEXT_UNITS: usize = 1024 * 1024; // UTF-16 units; a longer copy is left out of history, not cut
/// Set on a forwarded key (`forward_key`) to say Ctrl was held: Ctrl+1..9 arrives as `CTRL_KEY | VK_1..=VK_9`.
pub(crate) const CTRL_KEY: u16 = 0x8000;

// Panel layout in logical pixels (scaled by crate::sc).
pub(super) const PANEL_W: i32 = 356;
pub(super) const PANEL_MAX_H: i32 = 474;
pub(super) const HEAD_H: i32 = 126; // title row, the search row, then the category tabs
pub(super) const PAD_X: i32 = 14;
pub(super) const CARD_GAP: i32 = 8;
pub(super) const TEXT_CARD_H: i32 = 76;
const IMG_CARD_H: i32 = 108;
pub(super) const BTN_SZ: i32 = 26;
pub(super) const EMPTY_H: i32 = 168;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Text(String),
    Image { dib: Packed, thumb: Vec<u8>, w: i32, h: i32 },
    /// Files copied in Explorer (`CF_HDROP`): the paths, pasted back as a file list.
    Files(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub content: Content,
    pub pinned: bool,
    protected: bool,
    order: u64,
}

impl Entry {
    fn kept(&self) -> bool { self.pinned || self.protected }
    pub(super) fn image_bytes(&self) -> usize {
        match &self.content {
            Content::Image { dib, thumb, .. } => dib.size() + thumb.len(),
            Content::Text(_) | Content::Files(_) => 0,
        }
    }

    pub(super) fn card_height(&self) -> i32 {
        match self.content {
            Content::Text(_) | Content::Files(_) => TEXT_CARD_H,
            Content::Image { .. } => IMG_CARD_H,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    Close,
    Clear,
    TrashToggle,
    Filter(u8),
    Card(usize),
    Remove(usize),
    Protect(usize),
    Pin(usize),
}

pub(super) struct PanelState {
    pub(super) hwnd: HWND,
    pub(super) bar: HWND,
    pub(super) target: HWND,
    pub(super) scroll: i32,
    pub(super) sel: usize,
    pub(super) hover: Option<Hit>,
    pub(super) tracking: bool,
    pub(super) dragging: bool,
    pub(super) trash_view: bool,
    /// Category tab (see `FILTERS`): 0 all, 1 texts, 2 pictures, 3 files, 4 colours.
    pub(super) filter: u8,
    /// The search query typed into the panel (history view only; the trash clears it).
    pub(super) query: String,
}

/// The category tabs, in panel order: all, texts, pictures, files, colours
/// (SnowAir-style). The classification is derived from the stored text at
/// display time, so history and pins saved before colours existed need no
/// migration: a saved `#RRGGBB` pin simply lands on the colours tab.
pub(super) const FILTERS: u8 = 5;

/// Whether an entry belongs to category `f` (see `FILTERS`). A text that is
/// only a colour is a colour, not a text; a text that is only a path is a
/// file. A masked (sensitive) text belongs to "all" only: categorising it
/// would leak what it is, so it joins no other tab.
pub(super) fn in_filter(e: &Entry, f: u8) -> bool {
    use classify::Kind;
    let kind = match &e.content {
        Content::Text(s) => {
            if classify::mask_preview(s).is_some() {
                return f == 0;
            }
            Some(classify::classify(s))
        }
        _ => None,
    };
    match f {
        1 => matches!(kind, Some(Kind::Text | Kind::Link)),
        2 => matches!(e.content, Content::Image { .. }),
        3 => matches!(e.content, Content::Files(_)) || kind == Some(Kind::Path),
        4 => matches!(kind, Some(Kind::Color(_))),
        _ => true,
    }
}

/// The next category tab, wrapping; `back` walks the other way
/// (Ctrl+Tab / Ctrl+Shift+Tab, Right / Left).
pub(super) fn next_filter(f: u8, back: bool) -> u8 {
    if back { (f + FILTERS - 1) % FILTERS } else { (f + 1) % FILTERS }
}

thread_local! {
    pub(super) static HIST: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    pub(super) static PANEL: RefCell<Option<PanelState>> = const { RefCell::new(None) };
    pub(super) static CLASS_READY: Cell<bool> = const { Cell::new(false) };
}

/// Starts listening (WM_CLIPBOARDUPDATE comes to `bar`), with the saved pinned texts loaded first.
pub unsafe fn init(bar: HWND) {
    persist::load_into();
    trash::load_into();
    AddClipboardFormatListener(bar);
}

pub unsafe fn invalidate() {
    PANEL.with_borrow(|p| {
        if let Some(s) = p.as_ref() {
            InvalidateRect(s.hwnd, null(), 0);
        }
    });
}

/// True while the no-activate panel is open; the keyboard hook thread calls this to decide
/// whether to route navigation keys to it instead of the focused window underneath.
/// The newest copied text (the island's home panel shows it; Alt+V has the whole list).
pub(crate) fn recent_text() -> Option<String> {
    HIST.with_borrow(|v| v.iter().find_map(|e| match &e.content { Content::Text(t) => Some(t.clone()), _ => None }))
}

pub fn is_open() -> bool {
    PANEL_HW.load(Ordering::SeqCst) != 0
}

/// Forward a navigation key to the panel (called from the hook thread). Returns true if the
/// panel is open, so the hook eats the key instead of letting it reach the focused window.
/// Forward a key with its scan code and Shift state, so typing keys can be translated
/// to characters on the target window's layout (the search query).
pub unsafe fn forward_key_ex(vk: u16, scan: u16, shift: bool) -> bool {
    let hw = PANEL_HW.load(Ordering::SeqCst) as HWND;
    if hw.is_null() {
        return false;
    }
    PostMessageW(hw, KEY, vk as usize, (scan as isize) | ((shift as isize) << 16));
    true
}

pub(super) fn empty_hint(snip: winrust_common::shortcuts::Shortcut) -> String {
    if snip.is_none() {
        winrust_common::t!("Скопируйте текст или сделайте скриншот, чтобы сохранить изображение", "Copy text or take a screenshot to save an image", ja: "テキストのコピーやスクリーンショットで画像を保存できます", pt: "Copie texto ou faça uma captura de tela para salvar uma imagem", zh: "复制文本或截图以保存图片", es: "Copia texto o haz una captura de pantalla para guardar una imagen", de: "Text kopieren oder einen Screenshot für ein Bild machen", fr: "Copiez du texte ou faites une capture d’écran pour une image", tr: "Metin kopyala veya görsel kaydetmek için ekran görüntüsü al", tw: "複製文字或擷取螢幕畫面以儲存圖片", uk: "Скопіюйте текст або зробіть знімок екрана, щоб зберегти зображення").into()
    } else {
        winrust_common::tf!("Скопируйте текст или сделайте скриншот ({})", "Copy text or press {} to save an image", ja: "テキストのコピーや {} で画像を保存できます", pt: "Copie texto ou use {} para salvar uma imagem", zh: "复制文本或按 {} 截取图片", es: "Copia texto o pulsa {} para guardar una imagen", de: "Text kopieren oder {} für ein Bild drücken", fr: "Copiez du texte ou utilisez {} pour une image", tr: "Metin kopyala veya {} ile görsel yakala", tw: "複製文字或按 {} 擷取圖片", uk: "Скопіюйте текст або зробіть знімок екрана ({})", snip.format())
    }
}

mod card;
mod classify;
mod clipboard;
mod files;
mod ocr;
pub(crate) mod search;
mod draw;
mod keys;
mod layout;
pub(crate) use layout::clamp_to_work;
mod pack;
mod panel;
mod persist;
mod store;
mod trash;
mod wnd;
#[cfg(test)]
mod hist_tests;

pub use clipboard::{KEY, READ, on_update, read_done};
pub(crate) use clipboard::{get_text_capped, open as open_clipboard, set_text};
use clipboard::PANEL_HW;
use pack::Packed;
pub use panel::show;
