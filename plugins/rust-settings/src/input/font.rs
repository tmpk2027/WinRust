//! UI font picker helpers (split out of commands.rs).

use super::*;

/// Updates cached fonts and the `UI font…` row label without rebuilding all pages.
pub(crate) unsafe fn sync_ui_font_row(hwnd: HWND) {
    refresh_fonts();
    let face = winrust_common::style::ui_face().to_string();
    let (font, edit) = APP.with_borrow_mut(|a| {
        for p in &mut a.pages {
            for r in &mut p.rows {
                let r = match r {
                    Row::Hint(inner, _) => inner.as_mut(),
                    r => r,
                };
                if let Row::Item(_, val, Cmd::UiFont) = r {
                    *val = face.clone();
                }
            }
        }
        (a.fonts[0], a.edit)
    });
    // text fields already open keep the font they were made with unless told
    unsafe {
        for id in [APP_SEARCH, sidebar::NAV_SEARCH] {
            let ed = GetDlgItem(hwnd, id);
            if !ed.is_null() {
                SendMessageW(ed, WM_SETFONT, font as usize, 1);
            }
        }
        if edit != 0 {
            SendMessageW(edit as HWND, WM_SETFONT, font as usize, 1);
        }
        InvalidateRect(hwnd, null(), 0);
    }
}

/// Opens Windows' native font picker pre-seeded with `current` and returns the selected family name.
pub(crate) unsafe fn pick_ui_font(hwnd: HWND, current: &str) -> Option<String> {
    use windows_sys::Win32::{
        Graphics::Gdi::LOGFONTW,
        UI::Controls::Dialogs::{CF_INITTOLOGFONTSTRUCT, CF_SCREENFONTS, CHOOSEFONTW, ChooseFontW},
    };
    unsafe {
        let mut lf: LOGFONTW = std::mem::zeroed();
        lf.lfHeight = -16;
        lf.lfWeight = 400;
        for (dst, src) in lf.lfFaceName.iter_mut().zip(current.encode_utf16()) {
            *dst = src;
        }
        let mut cf: CHOOSEFONTW = std::mem::zeroed();
        cf.lStructSize = std::mem::size_of::<CHOOSEFONTW>() as u32;
        cf.hwndOwner = hwnd;
        cf.lpLogFont = &mut lf;
        cf.Flags = CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT;
        if ChooseFontW(&mut cf) == 0 {
            return None;
        }
        let end = lf.lfFaceName.iter().position(|&c| c == 0).unwrap_or(lf.lfFaceName.len());
        let name = String::from_utf16_lossy(&lf.lfFaceName[..end]).trim().to_string();
        (!name.is_empty()).then_some(name)
    }
}

