//! Clipboard card pieces: the border, the image preview, and the kind footer
//! (colour swatch / link site / file name) of a text card.

use super::*;
use super::classify::{Kind, color_hex, link_host, path_name};
use super::layout::*;
use super::pack::stretch;
use super::store::dib_dims;

pub(super) unsafe fn draw_card_border(dc: HDC, r: RECT, fill_c: u32, border_c: u32, border_px: i32, rad: i32) {
    if crate::style().light() && !crate::style().square() {
        crate::fill(dc, RECT { top: r.top + crate::sc(1), bottom: r.bottom + crate::sc(2), ..r }, crate::mix(crate::pal().bg, crate::pal().dim, 0.16), rad);
    }
    crate::fill(dc, r, border_c, rad);
    let inner = RECT {
        left: r.left + border_px,
        top: r.top + border_px,
        right: r.right - border_px,
        bottom: r.bottom - border_px,
    };
    if inner.right > inner.left && inner.bottom > inner.top {
        crate::fill(dc, inner, fill_c, (rad - border_px).max(0));
    }
}

/// `thumb`: the small picture of an image of `w` x `h`.
pub(super) unsafe fn draw_dib_preview(dc: HDC, thumb: &[u8], w: i32, h: i32, dst: RECT) {
    let Some((tw, th)) = dib_dims(thumb) else { return };
    let (dw, dh) = fit_image(w, h, dst.right - dst.left, dst.bottom - dst.top);
    let left = dst.left;
    let top = dst.top + ((dst.bottom - dst.top) - dh) / 2;
    let img_rc = RECT { left, top, right: left + dw, bottom: top + dh };

    let saved = SaveDC(dc);
    if !crate::style().square() {
        let rgn = CreateRoundRectRgn(img_rc.left, img_rc.top, img_rc.right + 1, img_rc.bottom + 1, crate::sc(8), crate::sc(8));
        if !rgn.is_null() {
            ExtSelectClipRgn(dc, rgn, RGN_AND);
            DeleteObject(rgn);
        }
    }
    stretch(dc, thumb, tw, th, img_rc);
    RestoreDC(dc, saved);
}

/// The footer of a text card that is a colour, a link, or a path: a swatch and its hex, the site, or the file name.
pub(super) unsafe fn draw_kind(dc: HDC, kind: Kind, s: &str, r: RECT, f_small: HFONT, f_glyph: HFONT, dim: u32, accent: u32, edge: u32) {
    let foot = RECT { top: r.bottom - crate::sc(18), ..r };
    let label = RECT { left: r.left + crate::sc(30), ..foot };
    SelectObject(dc, f_small);
    match kind {
        Kind::Color(c) => {
            let swatch = RECT { left: r.left, top: foot.top + crate::sc(2), right: r.left + crate::sc(24), bottom: foot.bottom - crate::sc(2) };
            crate::fill(dc, swatch, edge, crate::sc(4));
            crate::fill(dc, RECT { left: swatch.left + 1, top: swatch.top + 1, right: swatch.right - 1, bottom: swatch.bottom - 1 }, c, crate::sc(3));
            // The normalized hex beside the swatch; the card body keeps the
            // copied spelling, and clicking copies that original verbatim.
            crate::text(dc, &color_hex(s).unwrap_or_default(), label, dim, DT_LEFT);
        }
        Kind::Link | Kind::Path => {
            SelectObject(dc, f_glyph);
            crate::text(dc, if kind == Kind::Link { "\u{E774}" } else { "\u{E8B7}" }, RECT { right: r.left + crate::sc(24), ..foot }, accent, DT_CENTER);
            SelectObject(dc, f_small);
            let name = if kind == Kind::Link { link_host(s) } else { path_name(s) };
            crate::text(dc, &name, label, dim, DT_LEFT);
        }
        Kind::Text => {}
    }
}

/// The category tabs under the search row: all / texts / pictures / files /
/// colours, the picked one filled. Clickable, and Ctrl+Tab / Left / Right
/// walk them from the keyboard.
pub(super) unsafe fn draw_filter_tabs(dc: HDC, f_small: HFONT, text_c: u32, dim_c: u32, accent: u32, hover_c: u32) {
    let (filter, hover) = PANEL.with_borrow(|st| st.as_ref().map_or((0, None), |s| (s.filter, s.hover)));
    let labels = [
        winrust_common::t!("Все", "All", ja: "すべて", pt: "Tudo", zh: "全部", es: "Todo", de: "Alle", fr: "Tout", tr: "Tümü", tw: "全部", uk: "Усі"),
        winrust_common::t!("Текст", "Text", ja: "テキスト", pt: "Texto", zh: "文字", es: "Texto", de: "Text", fr: "Texte", tr: "Metin", tw: "文字", uk: "Текст"),
        winrust_common::t!("Картинки", "Images", ja: "画像", pt: "Imagens", zh: "图片", es: "Imágenes", de: "Bilder", fr: "Images", tr: "Görseller", tw: "圖片", uk: "Зображення"),
        winrust_common::t!("Файлы", "Files", ja: "ファイル", pt: "Arquivos", zh: "文件", es: "Archivos", de: "Dateien", fr: "Fichiers", tr: "Dosyalar", tw: "檔案", uk: "Файли"),
        winrust_common::t!("Цвета", "Colors", ja: "色", pt: "Cores", zh: "颜色", es: "Colores", de: "Farben", fr: "Couleurs", tr: "Renkler", tw: "顏色", uk: "Кольори"),
    ];
    SelectObject(dc, f_small);
    for (i, label) in labels.iter().enumerate() {
        let r = filter_tab_rect(i as u8);
        if filter == i as u8 {
            crate::fill(dc, r, accent, crate::sc(7));
            crate::text(dc, label, r, winrust_common::style::on_accent(), DT_CENTER);
        } else {
            if hover == Some(Hit::Filter(i as u8)) {
                crate::fill(dc, r, hover_c, crate::sc(7));
            }
            crate::text(dc, label, r, if hover == Some(Hit::Filter(i as u8)) { text_c } else { dim_c }, DT_CENTER);
        }
    }
}
