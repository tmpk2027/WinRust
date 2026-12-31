//! Clipboard history GDI card and DIB preview painting.

use super::*;
use super::card::{draw_card_border, draw_dib_preview, draw_filter_tabs, draw_kind};
use super::classify::{Kind, classify, mask_preview};
use super::layout::*;
use super::panel::mk_font;

pub(super) unsafe fn paint(hw: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(hw, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(hw, &mut cr);
    let (w, h) = (cr.right.max(1), cr.bottom.max(1));

    let dc = CreateCompatibleDC(wdc);
    let bmp = CreateCompatibleBitmap(wdc, w, h);
    let old_bmp = SelectObject(dc, bmp);
    SetBkMode(dc, TRANSPARENT as i32);
    winrust_common::dwrite::begin_text_frame(dc, w, h);

    let p = crate::pal();
    let light = crate::style().light();
    let bg = p.bg;
    let card_bg = winrust_common::style::card();
    let card_hover = if light { crate::mix(card_bg, p.accent, 0.06) } else { crate::mix(card_bg, p.text, 0.05) };
    let card_edge = if light { crate::mix(bg, p.line, 0.9) } else { crate::mix(card_bg, p.text, 0.08) };

    let outer_edge = if light { crate::mix(bg, p.dim, 0.3) } else { crate::mix(bg, p.text, 0.12) };
    crate::fill(dc, cr, outer_edge, 0);
    let inner_cr = RECT { left: 1, top: 1, right: (w - 1).max(1), bottom: (h - 1).max(1) };
    crate::fill(dc, inner_cr, bg, 0);
    winrust_common::style::backdrop(dc, inner_cr, crate::sc(100) as f32 / 100.0);

    let ui = winrust_common::style::ui_face();
    let ico = winrust_common::style::icon_face();
    let f_title = mk_font(15, FW_SEMIBOLD as i32, ui);
    let f_body = mk_font(13, FW_NORMAL as i32, ui);
    let f_small = mk_font(11, FW_NORMAL as i32, ui);
    let f_btn = mk_font(12, FW_MEDIUM as i32, ui);
    let f_glyph = mk_font(13, FW_NORMAL as i32, ico);
    let f_glyph_lg = mk_font(16, FW_NORMAL as i32, ico);

    let (scroll, sel, hover) = PANEL.with_borrow(|st| st.as_ref().map_or((0, 0, None), |s| (s.scroll, s.sel, s.hover)));

    // Top drag pill handle (matches Windows 11 clipboard flyout).
    crate::fill(dc, rc(PANEL_W / 2 - 18, 10, PANEL_W / 2 + 18, 13), crate::mix(bg, p.dim, 0.45), crate::sc(3));

    // Close × button at top-right.
    let close_rc = close_btn_rect();
    if hover == Some(Hit::Close) {
        crate::fill(dc, close_rc, crate::mix(bg, p.text, 0.10), crate::sc(6));
    }
    SelectObject(dc, f_glyph);
    crate::text(dc, "\u{E711}", close_rc, if hover == Some(Hit::Close) { p.text } else { p.dim }, DT_CENTER);

    // Header row: icon + title on left, trash toggle and "Clear all" flush with the card right edge.
    // In the trash view the title carries the count and the toggle becomes a back arrow.
    let trash_view = super::trash::showing();
    let trash_n = super::trash::count();
    SelectObject(dc, f_glyph_lg);
    crate::text(dc, if trash_view { "\u{E74D}" } else { "\u{E77F}" }, rc(PAD_X, 30, PAD_X + 22, 56), p.accent, DT_CENTER);
    SelectObject(dc, f_title);
    let title = if trash_view {
        let n = trash_n;
        winrust_common::tf!("Корзина ({n})", "Trash ({n})", ja: "ごみ箱 ({n})", pt: "Lixeira ({n})", zh: "回收站 ({n})", es: "Papelera ({n})", de: "Papierkorb ({n})", fr: "Corbeille ({n})", tr: "Geri Dönüşüm Kutusu ({n})", tw: "資源回收筒 ({n})", uk: "Кошик ({n})")
    } else {
        winrust_common::t!("Буфер обмена", "Clipboard", ja: "クリップボード", pt: "Área de transferência", zh: "剪贴板", es: "Portapapeles", de: "Zwischenablage", fr: "Presse-papiers", tr: "Pano", tw: "剪貼簿", uk: "Буфер обміну").into()
    };
    crate::text(dc, &title, rc(PAD_X + 26, 30, PANEL_W - PAD_X - 130, 56), p.text, DT_LEFT);

    if trash_view || trash_n > 0 {
        let tr_rc = trash_btn_rect();
        let tr_hot = hover == Some(Hit::TrashToggle);
        if tr_hot { crate::fill(dc, tr_rc, crate::mix(bg, p.accent, 0.22), crate::sc(6)); }
        SelectObject(dc, f_glyph);
        crate::text(dc, if trash_view { "\u{E72B}" } else { "\u{E74D}" }, tr_rc, if tr_hot { p.accent } else { p.dim }, DT_CENTER);
    }

    if !trash_view {
        let query = PANEL.with_borrow(|st| st.as_ref().map_or(String::new(), |s| s.query.clone()));
        super::search::draw_row(dc, &query, f_body, f_glyph, p.text, p.dim, card_bg, card_edge);
        draw_filter_tabs(dc, f_btn, p.text, p.dim, p.accent, crate::mix(bg, p.text, 0.08));
    }
    super::trash::with_list(|v| {
        if !v.is_empty() {
            let clr_rc = clear_btn_rect();
            let has_unpinned = if trash_view { true } else { v.iter().any(|e| !e.kept()) };
            let clr_label = if trash_view {
                winrust_common::t!("Опустошить", "Empty trash", ja: "ごみ箱を空に", pt: "Esvaziar lixeira", zh: "清空回收站", es: "Vaciar papelera", de: "Papierkorb leeren", fr: "Vider la corbeille", tr: "Kutuyu boşalt", tw: "清空資源回收筒", uk: "Очистити кошик")
            } else {
                winrust_common::t!("Очистить всё", "Clear all", ja: "すべてクリア", pt: "Limpar tudo", zh: "全部清除", es: "Borrar todo", de: "Alle löschen", fr: "Tout effacer", tr: "Hepsini temizle", tw: "全部清除", uk: "Очистити все")
            };
            let hot = has_unpinned && hover == Some(Hit::Clear);
            let cfill = if hot { crate::mix(card_bg, p.text, 0.08) } else { card_bg };
            draw_card_border(dc, clr_rc, cfill, card_edge, 1, crate::sc(6));
            SelectObject(dc, f_btn);
            crate::text(dc, clr_label, clr_rc, if has_unpinned { p.text } else { p.dim }, DT_CENTER);
        }

        let (_, panel_h) = content_and_panel_h(v);
        if v.is_empty() {
            SelectObject(dc, f_glyph_lg);
            crate::text(dc, if trash_view { "\u{E74D}" } else { "\u{E77F}" }, rc(0, HEAD_H + 30, PANEL_W, HEAD_H + 62), p.dim, DT_CENTER);
            SelectObject(dc, f_title);
            let query = PANEL.with_borrow(|st| st.as_ref().map_or(String::new(), |s| s.query.clone()));
            let filtered = !trash_view && PANEL.with_borrow(|st| st.as_ref().is_some_and(|s| s.filter != 0));
            let empty_t = if !trash_view && !query.trim().is_empty() {
                super::search::no_match(query.trim())
            } else if filtered {
                winrust_common::t!("В этой категории пусто", "Nothing in this category", ja: "このカテゴリは空です", pt: "Nada nesta categoria", zh: "该分类暂无记录", es: "Nada en esta categoría", de: "Nichts in dieser Kategorie", fr: "Rien dans cette catégorie", tr: "Bu kategoride bir şey yok", tw: "此分類暫無記錄", uk: "У цій категорії порожньо").into()
            } else if trash_view {
                winrust_common::t!("Корзина пуста", "Trash is empty", ja: "ごみ箱は空です", pt: "A lixeira está vazia", zh: "回收站是空的", es: "La papelera está vacía", de: "Papierkorb ist leer", fr: "La corbeille est vide", tr: "Geri Dönüşüm Kutusu boş", tw: "資源回收筒是空的", uk: "Кошик порожній").into()
            } else {
                winrust_common::t!("Буфер обмена пуст", "Nothing here yet", ja: "履歴は空です", pt: "Nada aqui ainda", zh: "剪贴板为空", es: "El portapapeles está vacío", de: "Zwischenablage ist leer", fr: "Presse-papiers vide", tr: "Pano geçmişi boş", tw: "剪貼簿是空的", uk: "Буфер обміну порожній").into()
            };
            crate::text(dc, &empty_t, rc(PAD_X, HEAD_H + 66, PANEL_W - PAD_X, HEAD_H + 92), p.text, DT_CENTER);
            SelectObject(dc, f_small);
            let empty_s = if filtered && query.trim().is_empty() {
                winrust_common::t!("Ctrl+Tab переключает категории", "Ctrl+Tab switches category", zh: "按 Ctrl+Tab 或 ←/→ 切换分类", tw: "按 Ctrl+Tab 或 ←/→ 切換分類").into()
            } else if !trash_view && !query.trim().is_empty() {
                winrust_common::t!("Esc очищает поиск", "Esc clears the search", zh: "按 Esc 清除搜索", tw: "按 Esc 清除搜尋").into()
            } else if trash_view {
                winrust_common::t!("Удалённые карточки попадут сюда, их можно вернуть", "Deleted cards land here and can be restored", ja: "削除したカードはここに入り、復元できます", pt: "Cartões excluídos vêm para cá e podem ser restaurados", zh: "删除的卡片会先到这里，可以恢复", es: "Las tarjetas borradas llegan aquí y se pueden restaurar", de: "Gelöschte Karten landen hier und lassen sich wiederherstellen", fr: "Les cartes supprimées arrivent ici et peuvent être restaurées", tr: "Silinen kartlar buraya gelir ve geri yüklenebilir", tw: "刪除的卡片會先到這裡，可以還原", uk: "Видалені картки потраплять сюди, їх можна повернути").into()
            } else {
                empty_hint(winrust_common::shortcuts::get(winrust_common::shortcuts::Action::BarSnip))
            };
            let sr = rc(PAD_X + 12, HEAD_H + 96, PANEL_W - PAD_X - 12, HEAD_H + 146);
            winrust_common::dwrite::draw_text(dc, &empty_s, sr, p.dim, DT_CENTER | DT_WORDBREAK | DT_NOPREFIX);
            return;
        }

        // Clip card list strictly below the header so scrolling never bleeds over the title.
        let view_top = crate::sc(HEAD_H);
        let view_bot = h - crate::sc(6);
        let saved = SaveDC(dc);
        IntersectClipRect(dc, 0, view_top, w, view_bot);

        for (i, (top, bottom)) in card_spans(v).into_iter().enumerate() {
        let (card, rem_rc, pin_rc, lock_rc) = card_rects(top, bottom, scroll);
            if card.bottom <= view_top || card.top >= view_bot {
                continue;
            }
            let entry = &v[i];
            let is_sel = i == sel;
            let is_hot = matches!(hover, Some(Hit::Card(j) | Hit::Remove(j) | Hit::Pin(j) | Hit::Protect(j)) if j == i);
            let bg_c = if is_hot { card_hover } else { card_bg };
            let (b_col, b_px) = if is_sel { (p.accent, crate::sc(2).max(2)) } else { (card_edge, 1) };
            draw_card_border(dc, card, bg_c, b_col, b_px, crate::sc(10));

            let mut content_r = RECT {
                left: card.left + crate::sc(12),
                top: card.top + crate::sc(9),
            right: if trash_view { pin_rc.left - crate::sc(8) } else { lock_rc.left - crate::sc(8) },
                bottom: card.bottom - crate::sc(9),
            };
            // The first nine cards carry their Ctrl+digit number; the content steps aside for it.
            if !trash_view && i < 9 {
                let badge = RECT { left: content_r.left, top: content_r.top, right: content_r.left + crate::sc(16), bottom: content_r.top + crate::sc(16) };
                crate::fill(dc, badge, if is_sel { p.accent } else { crate::mix(bg_c, p.accent, 0.35) }, crate::sc(5));
                SelectObject(dc, f_small);
                crate::text(dc, &(i + 1).to_string(), badge, if is_sel { winrust_common::style::on_accent() } else { p.text }, DT_CENTER);
                content_r.left += crate::sc(22);
            }
            match &entry.content {
                Content::Text(s) => {
                    // A masked card shows no derived footer either (swatch, site, file name).
                    let kind = if mask_preview(s).is_some() { Kind::Text } else { classify(s) };
                    let text_r = if kind == Kind::Text { content_r } else { RECT { bottom: content_r.bottom - crate::sc(20), ..content_r } };
                    SelectObject(dc, f_body);
                    winrust_common::dwrite::draw_text(dc, &mask_preview(s).unwrap_or_else(|| preview_text(s)), text_r, if trash_view { p.dim } else { p.text }, DT_LEFT | DT_TOP | DT_WORDBREAK | DT_END_ELLIPSIS | DT_NOPREFIX);
                    draw_kind(dc, kind, s, content_r, f_small, f_glyph, p.dim, p.accent, card_edge);
                }
                Content::Files(paths) => {
                    let text_r = RECT { bottom: content_r.bottom - crate::sc(20), ..content_r };
                    SelectObject(dc, f_body);
                    winrust_common::dwrite::draw_text(dc, &super::files::preview(paths), text_r, if trash_view { p.dim } else { p.text }, DT_LEFT | DT_TOP | DT_WORDBREAK | DT_END_ELLIPSIS | DT_NOPREFIX);
                    SelectObject(dc, f_glyph);
                    crate::text(dc, "\u{E8B7}", RECT { right: content_r.left + crate::sc(24), top: content_r.bottom - crate::sc(18), ..content_r }, p.accent, DT_CENTER);
                    SelectObject(dc, f_small);
                    crate::text(dc, &super::files::footer(paths), RECT { left: content_r.left + crate::sc(30), top: content_r.bottom - crate::sc(18), ..content_r }, p.dim, DT_LEFT);
                }
                Content::Image { thumb, w: iw, h: ih, .. } => {
                    let img_area = RECT { bottom: content_r.bottom - crate::sc(16), ..content_r };
                    draw_dib_preview(dc, thumb, *iw, *ih, img_area);
                    SelectObject(dc, f_small);
                    let dim_rc = RECT { top: content_r.bottom - crate::sc(15), ..content_r };
                    crate::text(dc, &super::ocr::footer(entry).unwrap_or_default(), dim_rc, p.dim, DT_LEFT);
                }
            }

            // Right-column action buttons: Remove (×) on top, Pin on bottom (matching Win11 layout).
            let rem_hot = hover == Some(Hit::Remove(i));
            if rem_hot {
                crate::fill(dc, rem_rc, crate::mix(bg_c, crate::BAD, 0.22), crate::sc(6));
            }
            SelectObject(dc, f_glyph);
            crate::text(dc, "\u{E711}", rem_rc, if rem_hot { crate::BAD } else { p.dim }, DT_CENTER);

            let pin_hot = hover == Some(Hit::Pin(i));
            if trash_view {
                if pin_hot { crate::fill(dc, pin_rc, crate::mix(bg_c, p.accent, 0.28), crate::sc(6)); }
                SelectObject(dc, f_glyph);
                crate::text(dc, "\u{E7A7}", pin_rc, if pin_hot { p.accent } else { p.dim }, DT_CENTER);
            } else if entry.pinned {
                crate::fill(dc, pin_rc, crate::mix(bg_c, p.accent, if pin_hot { 0.28 } else { 0.16 }), crate::sc(6));
            } else if pin_hot {
                crate::fill(dc, pin_rc, crate::mix(bg_c, p.text, 0.10), crate::sc(6));
            }
            // \u{E718} = Pin (angled), \u{E840} = Pinned (solid/upright) in Segoe MDL2 / Fluent Icons.
            if !trash_view { crate::text(dc, if entry.pinned { "\u{E840}" } else { "\u{E718}" }, pin_rc, if entry.pinned { p.accent } else if pin_hot { p.text } else { p.dim }, DT_CENTER); }
        let lock_hot = !trash_view && hover == Some(Hit::Protect(i));
        if !trash_view && (entry.protected || lock_hot) {
            crate::fill(dc, lock_rc, crate::mix(bg_c, p.accent, if lock_hot { 0.28 } else { 0.16 }), crate::sc(6));
        }
        if !trash_view {
            crate::text(dc, if entry.protected { "\u{E72E}" } else { "\u{E785}" }, lock_rc, if entry.protected { p.accent } else { p.dim }, DT_CENTER);
        }
        if lock_hot || pin_hot {
            let label = if trash_view {
                winrust_common::t!("Вернуть в историю", "Restore to history", zh: "恢复到剪贴板历史", tw: "還原到剪貼簿歷史", ja: "履歴に戻す", pt: "Restaurar para o histórico", cs: "Obnovit do historie", es: "Restaurar al historial", de: "In Verlauf wiederherstellen", fr: "Restaurer dans l’historique", tr: "Geçmişe geri yükle", ko: "기록으로 복원", uk: "Повернути в історію")
            } else if lock_hot {
                winrust_common::t!("Защита от очистки", "Keep on clear", zh: "防清空，保留原位", tw: "清除時保留", ja: "クリア時に残す", pt: "Manter ao limpar", cs: "Ponechat při vymazání", es: "Conservar al borrar", de: "Beim Leeren behalten", fr: "Garder à l’effacement", tr: "Temizlerken koru", ko: "지울 때 유지", uk: "Захист від очищення")
            } else {
                winrust_common::t!("Закрепить вверху", "Pin to top", zh: "置顶并防清空", tw: "置頂並保留", ja: "先頭に固定", pt: "Fixar no topo", cs: "Připnout nahoru", es: "Fijar arriba", de: "Oben anheften", fr: "Épingler en haut", tr: "Üste sabitle", ko: "맨 위에 고정", uk: "Закріпити вгорі")
            };
            let hint = RECT { left: content_r.left, right: content_r.right, ..lock_rc };
            winrust_common::dwrite::flush_text_frame();
            crate::fill(dc, hint, p.text, crate::sc(6));
            SelectObject(dc, f_small);
            crate::text(dc, label, hint, bg_c, DT_CENTER);
        }
        }

        // Subtle scrollbar thumb when content exceeds viewport.
        let ms = max_scroll(v, panel_h);
        if ms > 0 {
            let (content_h, _) = content_and_panel_h(v);
            let track_t = view_top + crate::sc(4);
            let track_h = (view_bot - track_t - crate::sc(4)).max(1);
            let thumb_h = ((track_h as f32 * (panel_h - HEAD_H) as f32 / content_h.max(1) as f32) as i32).clamp(crate::sc(24), track_h);
            let thumb_y = track_t + ((track_h - thumb_h) as f32 * (scroll as f32 / ms as f32)) as i32;
            let bar_rc = RECT { left: w - crate::sc(6), top: thumb_y, right: w - crate::sc(3), bottom: thumb_y + thumb_h };
            crate::fill(dc, bar_rc, crate::mix(bg, p.dim, 0.55), crate::sc(3));
        }

        RestoreDC(dc, saved);
    });

    winrust_common::dwrite::finish_text_frame();
    BitBlt(wdc, 0, 0, w, h, dc, 0, 0, SRCCOPY);
    for f in [f_title, f_body, f_small, f_btn, f_glyph, f_glyph_lg] {
        DeleteObject(f as _);
    }
    SelectObject(dc, old_bmp);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(hw, &ps);
}

