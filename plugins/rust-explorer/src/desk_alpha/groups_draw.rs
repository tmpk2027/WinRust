//! Smart-group glass boxes drawn behind desktop icons: deep glass, rainbow
//! top line, title + count, matching the WinRust coloured-flow look. Merged
//! boxes draw tab pills in the title row; a mapped-folder box also paints its
//! real items (icon + label, click selects, double-click opens).
use super::*;
use super::label::ensure_label;
use crate::{desk_icons::{self, draw_rounded_rect}, ui};
use winrust_common::{t, tf};

pub(super) unsafe fn draw_boxes(g: *mut GpGraphics, eff: RECT, font_px: f32) {
    let views = crate::desk::BOX_VIEWS.with_borrow(|v| v.clone());
    let selected = crate::desk::selected_item();
    for (bi, view) in views.iter().enumerate() {
        let (l, t, r, b) = view.rect;
        let rect = RECT { left: l + ui::sc(4), top: t + ui::sc(2), right: r - ui::sc(4), bottom: b - ui::sc(2) };
        if !rects_intersect(rect, eff) { continue; }
        let hues = [0x50C8FFu32, 0xFFBE3C, 0x5AE6A0, 0xC878FF, 0xFF6EA0, 0x64DCFF];
        let hue = hues[bi % hues.len()];
        draw_rounded_rect(g, rect, ui::sc(16) as f32, 0xB416_1828, Some((argb(190, hue), 1.6)));
        let line = RECT { left: rect.left + ui::sc(14), top: rect.top + 2, right: rect.right - ui::sc(14), bottom: rect.top + 5 };
        draw_rounded_rect(g, line, 1.5, argb(235, hue), None);
        if view.tabs.is_empty() {
            let label = format!("{}  {} {}", view.title, view.total, if view.collapsed { "▸" } else { "▾" });
            if let Some((lbl, lw, lh, _, pad)) = ensure_label(&label, (rect.right - rect.left - ui::sc(16)).max(24), font_px * 1.05, 1) {
                GdipDrawImageRectI(g, lbl as *mut GpImage, rect.left + ui::sc(14), rect.top + ui::sc(8) - pad, lw, lh);
            }
        } else {
            for tab in &view.tabs {
                let tr = RECT { left: tab.rect.0, top: tab.rect.1, right: tab.rect.2, bottom: tab.rect.3 };
                let fill = if tab.active { argb(120, hue) } else { 0x33FF_FFFF };
                draw_rounded_rect(g, tr, ui::sc(10) as f32, fill, Some((argb(if tab.active { 230 } else { 90 }, hue), 1.2)));
                let label = format!("{} {}", tab.name, tab.count);
                if let Some((lbl, lw, lh, _, pad)) = ensure_label(&label, (tr.right - tr.left - ui::sc(10)).max(20), font_px, 1) {
                    GdipDrawImageRectI(g, lbl as *mut GpImage, tr.left + ((tr.right - tr.left - lw) / 2).max(2), tr.top + ((tr.bottom - tr.top - lh) / 2).max(0) - pad, lw, lh);
                }
            }
        }
        // mapped-folder items: real files, painted in their grid cells
        let icon_px = ui::sc(crate::desk_metrics::desktop_metrics(crate::desktop_scale()).0).max(1);
        for item in &view.items {
            let cell = RECT { left: item.rect.0, top: item.rect.1, right: item.rect.2, bottom: item.rect.3 };
            if !rects_intersect(cell, eff) { continue; }
            let cx = (cell.left + cell.right) / 2;
            if selected.as_ref() == Some(&item.path) {
                let tile = RECT { left: cell.left + ui::sc(4), top: cell.top + ui::sc(2), right: cell.right - ui::sc(4), bottom: cell.bottom - ui::sc(2) };
                draw_rounded_rect(g, tile, ui::sc(10) as f32, 0x3DFF_FFFF, Some((0x9EFF_FFFF, 1.0)));
            }
            let gp = desk_icons::get_cached(item.sys_idx, icon_px);
            if !gp.is_null() {
                GdipDrawImageRectI(g, gp as *mut GpImage, cx - icon_px / 2, cell.top + ui::sc(6), icon_px, icon_px);
            }
            if let Some((lbl, lw, lh, _, pad)) = ensure_label(&item.name, (cell.right - cell.left - ui::sc(8)).max(24), font_px, 2) {
                GdipDrawImageRectI(g, lbl as *mut GpImage, cx - lw / 2, cell.top + ui::sc(6) + icon_px + ui::sc(4) - pad, lw, lh);
            }
        }
        if view.folder.is_some() && !view.collapsed && view.items.is_empty() {
            let hint = if view.total == 0 {
                t!("空文件夹 · 把文件拖到这里", "Empty folder · drop files here", zh: "空文件夹 · 把文件拖到这里", tw: "空資料夾 · 把檔案拖到這裡")
            } else {
                t!("文件夹不可用 · 双击打开", "Folder unavailable · double-click to open", zh: "文件夹打不开 · 双击试试", tw: "資料夾打不開 · 雙擊試試")
            };
            if let Some((lbl, lw, lh, _, pad)) = ensure_label(hint, (rect.right - rect.left - ui::sc(16)).max(24), font_px, 2) {
                GdipDrawImageRectI(g, lbl as *mut GpImage, rect.left + ui::sc(14), view.title_bot + ui::sc(8) - pad, lw, lh);
            }
        } else if view.folder.is_some() && view.total > view.items.len() && !view.collapsed {
            let more = view.total - view.items.len();
            let hint = tf!("还有 {more} 个 · 双击打开文件夹", "{more} more · double-click to open the folder", zh: "还有 {more} 个 · 双击打开文件夹", tw: "還有 {more} 個 · 雙擊開啟資料夾");
            if let Some((lbl, lw, lh, _, pad)) = ensure_label(&hint, (rect.right - rect.left - ui::sc(16)).max(24), font_px, 1) {
                GdipDrawImageRectI(g, lbl as *mut GpImage, rect.left + ui::sc(14), rect.bottom - lh - ui::sc(4) + pad, lw, lh);
            }
        }
    }
}
