//! Smart-group glass boxes drawn behind desktop icons: deep glass, rainbow
//! top line, title + count, matching the WinRust coloured-flow look.
use super::*;
use super::label::ensure_label;
use crate::{desk_icons::draw_rounded_rect, ui};

pub(super) unsafe fn draw_boxes(g: *mut GpGraphics, eff: RECT, font_px: f32) {
    // Smart-group glass boxes behind the icons: deep glass, rainbow top line, title + count.
    for (bi, (title, (l, t, r, b), collapsed, count, _)) in crate::desk::GROUP_BOXES.with_borrow(|v| v.clone()).iter().enumerate() {
        let rect = RECT { left: l + ui::sc(4), top: t + ui::sc(2), right: r - ui::sc(4), bottom: b - ui::sc(2) };
        if !rects_intersect(rect, eff) { continue; }
        let hues = [0x50C8FFu32, 0xFFBE3C, 0x5AE6A0, 0xC878FF, 0xFF6EA0, 0x64DCFF];
        let hue = hues[bi % hues.len()];
        draw_rounded_rect(g, rect, ui::sc(16) as f32, 0xB416_1828, Some((argb(190, hue), 1.6)));
        let line = RECT { left: rect.left + ui::sc(14), top: rect.top + 2, right: rect.right - ui::sc(14), bottom: rect.top + 5 };
        draw_rounded_rect(g, line, 1.5, argb(235, hue), None);
        let label = format!("{}  {} {}", title, count, if *collapsed { "▸" } else { "▾" });
        if let Some((lbl, lw, lh, _, pad)) = ensure_label(&label, (rect.right - rect.left - ui::sc(16)).max(24), font_px * 1.05, 1) {
            GdipDrawImageRectI(g, lbl as *mut GpImage, rect.left + ui::sc(14), rect.top + ui::sc(8) - pad, lw, lh);
        }
    }
}
