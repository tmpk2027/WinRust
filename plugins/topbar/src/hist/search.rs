//! Panel search (DeskBox): typing while the panel is open filters the cards by text, file
//! path, or the OCR words of a picture. The panel never takes focus, so the keyboard hook
//! forwards typing keys here (see `run/hook.rs`); Ctrl+V pastes a query instead, which is how
//! a Chinese query gets in (no IME composition reaches a no-activate panel). A card whose
//! preview is masked never matches: search must not become a way to probe a secret.

use super::*;
use super::classify::{color_hex, mask_preview};
use super::layout::rc;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, GetKeyboardLayout, ToUnicodeEx, VK_BACK, VK_CAPITAL, VK_SHIFT};
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

pub(super) const MAX_QUERY_CHARS: usize = 64;

/// Whether the hook should forward this key to the panel as search typing (no Ctrl/Win/Alt:
/// those chords keep their own meanings, Ctrl+V included, handled separately).
pub(crate) fn wants_typing(vk: u16) -> bool {
    matches!(vk, VK_BACK | VK_SPACE | 0x30..=0x39 | 0x41..=0x5A | 0x60..=0x6F | 0xBA..=0xC0 | 0xDB..=0xDF | 0xE2)
}

/// Does a card match every word of `query`? An empty query matches everything.
pub(super) fn matches(e: &Entry, query: &str) -> bool {
    matches_with(e, query, super::ocr::search_text(e).as_deref())
}

/// `matches` with the OCR text handed in, so the rule is testable without the index.
fn matches_with(e: &Entry, query: &str, ocr: Option<&str>) -> bool {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if terms.is_empty() {
        return true;
    }
    let hay: Vec<String> = match &e.content {
        Content::Text(s) => {
            if mask_preview(s).is_some() {
                return false; // masked cards are not searchable, not even by guessing
            }
            let mut v = vec![s.to_lowercase()];
            if let Some(hex) = color_hex(s) {
                // A colour card also answers to its normalized hex and to the
                // word for its category, whatever spelling was copied.
                v.push(hex.to_lowercase());
                v.push("color colour 颜色 顏色".into());
            }
            v
        }
        Content::Files(paths) => {
            let mut v: Vec<String> = paths.iter().map(|p| p.to_lowercase()).collect();
            v.push("file files 文件 檔案".into());
            v
        }
        Content::Image { .. } => {
            let mut v = vec!["image picture ocr 图片 圖片".to_string()];
            if let Some(t) = ocr {
                v.push(t.to_lowercase());
            }
            v
        }
    };
    terms.iter().all(|t| hay.iter().any(|h| h.contains(t.as_str())))
}

/// One forwarded typing key applied to the query. True when the query changed.
pub(super) unsafe fn apply_key(query: &mut String, vk: u16, scan: u16, shift: bool, target: HWND) -> bool {
    if vk == VK_BACK {
        return query.pop().is_some();
    }
    let mut changed = false;
    for ch in translate(vk, scan, shift, target) {
        if ch >= ' ' && ch != '\u{7f}' && query.chars().count() < MAX_QUERY_CHARS {
            query.push(ch);
            changed = true;
        }
    }
    changed
}

/// The characters a key press types on the target window's layout (dead keys preserved).
unsafe fn translate(vk: u16, scan: u16, shift: bool, target: HWND) -> Vec<char> {
    let mut ks = [0u8; 256];
    if shift {
        ks[VK_SHIFT as usize] = 0x80;
    }
    if GetKeyState(VK_CAPITAL as i32) & 1 != 0 {
        ks[VK_CAPITAL as usize] = 0x01;
    }
    let tid = if !target.is_null() && IsWindow(target) != 0 { GetWindowThreadProcessId(target, null_mut()) } else { 0 };
    let mut buf = [0u16; 8];
    let n = ToUnicodeEx(vk as u32, scan as u32, ks.as_ptr(), buf.as_mut_ptr(), buf.len() as i32, 0x4, GetKeyboardLayout(tid));
    if n > 0 {
        char::decode_utf16(buf[..n as usize].iter().copied()).filter_map(Result::ok).collect()
    } else {
        Vec::new()
    }
}

/// The search row under the panel title: the query, or the hint that typing searches.
pub(super) unsafe fn draw_row(dc: HDC, query: &str, f_body: HFONT, f_glyph: HFONT, text_c: u32, dim_c: u32, fill_c: u32, edge_c: u32) {
    let row = rc(PAD_X, HEAD_H - 68, PANEL_W - PAD_X, HEAD_H - 40); // above the category tabs
    crate::fill(dc, row, edge_c, crate::sc(8));
    crate::fill(dc, RECT { left: row.left + 1, top: row.top + 1, right: row.right - 1, bottom: row.bottom - 1 }, fill_c, crate::sc(7));
    SelectObject(dc, f_glyph);
    crate::text(dc, "\u{E721}", RECT { left: row.left + crate::sc(6), right: row.left + crate::sc(30), ..row }, dim_c, DT_CENTER);
    SelectObject(dc, f_body);
    let label = RECT { left: row.left + crate::sc(32), right: row.right - crate::sc(8), ..row };
    if query.is_empty() {
        let hint = winrust_common::t!("Поиск: текст, файлы, текст на картинках", "Search text, files, words in pictures", zh: "搜索文本、文件、图中文字（输入或 Ctrl+V 粘贴）", tw: "搜尋文字、檔案、圖中文字（輸入或 Ctrl+V 貼上）");
        crate::text(dc, hint, label, dim_c, DT_LEFT);
    } else {
        crate::text(dc, &format!("{query}\u{2502}"), label, text_c, DT_LEFT);
    }
}

/// The empty-list line while a query matches nothing (not "the clipboard is empty").
pub(super) fn no_match(query: &str) -> String {
    winrust_common::tf!("Ничего не найдено: {query}", "No matches for {query}", zh: "没有匹配「{query}」的记录", tw: "沒有符合「{query}」的記錄")
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::pack::Packed;

    fn entry(content: Content) -> Entry {
        Entry { content, pinned: false, protected: false, order: 0 }
    }

    #[test]
    fn search_covers_text_files_and_ocr_words() {
        let text = entry(Content::Text("Quarterly Report draft".into()));
        assert!(matches_with(&text, "report draft", None));
        assert!(!matches_with(&text, "report final", None), "every word must match");
        assert!(matches_with(&text, "  ", None), "empty query matches all");
        let files = entry(Content::Files(vec![r"C:\work\预算.xlsx".into()]));
        assert!(matches_with(&files, "预算", None));
        assert!(matches_with(&files, "文件", None));
        assert!(!matches_with(&files, "report", None));
        let img = entry(Content::Image { dib: Packed::new(vec![0; 64]), thumb: vec![], w: 10, h: 10 });
        assert!(matches_with(&img, "发票", Some("增值税发票\n合计 100")));
        assert!(matches_with(&img, "图片", None));
        assert!(!matches_with(&img, "发票", None), "no OCR text yet: no match, not a guess");
    }

    #[test]
    fn a_colour_answers_to_its_hex_and_category() {
        let c = entry(Content::Text("hsl(0, 100%, 50%)".into()));
        assert!(matches_with(&c, "#ff0000", None));
        assert!(matches_with(&c, "颜色", None));
        assert!(matches_with(&c, "hsl", None), "the copied spelling still matches");
        assert!(!matches_with(&c, "#00ff00", None));
    }

    #[test]
    fn a_masked_card_never_matches() {
        let secret = entry(Content::Text("password: hunter2".into()));
        assert!(!matches_with(&secret, "hunter2", None));
        assert!(!matches_with(&secret, "password", None));
        assert!(matches_with(&secret, "", None), "but it still shows unfiltered, masked");
    }

    #[test]
    fn typing_keys_are_forwarded_and_chords_are_not() {
        for vk in [VK_BACK, VK_SPACE, b'A' as u16, b'0' as u16] {
            assert!(wants_typing(vk));
        }
        for vk in [VK_ESCAPE, VK_RETURN, VK_TAB, VK_DELETE, VK_F1] {
            assert!(!wants_typing(vk));
        }
    }
}
