//! Desktop widgets painted in the same glass as the smart-group boxes: deep
//! glass, rainbow top line, title + fold chevron, then the cached data lines
//! (desktop::widget_data) with a thin bar under percent lines. Drawn after the
//! group boxes, before the icons, so widgets sit in the boxes' layer.

use super::*;
use super::label::ensure_label;
use crate::desktop::widgets::Kind;
use crate::{desk_icons::draw_rounded_rect, ui};

fn hue(kind: Kind) -> u32 {
    match kind {
        Kind::Clock => 0x50C8FF,
        Kind::System => 0x5AE6A0,
        Kind::Weather => 0xFFBE3C,
        Kind::Todo => 0xC878FF,
        Kind::Note => 0xFF6EA0,
        Kind::Countdown => 0x64DCFF,
    }
}

pub(super) unsafe fn draw_widgets(g: *mut GpGraphics, eff: RECT, font_px: f32) {
    let views = crate::desk::WIDGET_VIEWS.with_borrow(|v| v.clone());
    for view in &views {
        let (l, t, r, b) = view.rect;
        let rect = RECT { left: l + ui::sc(4), top: t + ui::sc(2), right: r - ui::sc(4), bottom: b - ui::sc(2) };
        if !rects_intersect(rect, eff) { continue; }
        let hue = hue(view.kind);
        draw_rounded_rect(g, rect, ui::sc(16) as f32, 0xB416_1828, Some((argb(190, hue), 1.6)));
        let line = RECT { left: rect.left + ui::sc(14), top: rect.top + 2, right: rect.right - ui::sc(14), bottom: rect.top + 5 };
        draw_rounded_rect(g, line, 1.5, argb(235, hue), None);
        // title left, fold chevron at the right end (its click zone in widget_host)
        if let Some((lbl, lw, lh, _, pad)) = ensure_label(view.kind.title(), (rect.right - rect.left - ui::sc(52)).max(24), font_px * 1.05, 1) {
            GdipDrawImageRectI(g, lbl as *mut GpImage, rect.left + ui::sc(14), rect.top + ui::sc(8) - pad, lw, lh);
        }
        let chevron = if view.collapsed { "▸" } else { "▾" };
        if let Some((lbl, lw, lh, _, pad)) = ensure_label(chevron, ui::sc(24), font_px * 1.05, 1) {
            GdipDrawImageRectI(g, lbl as *mut GpImage, rect.right - ui::sc(14) - lw, rect.top + ui::sc(8) - pad, lw, lh);
        }
        if view.collapsed { continue; }
        let mut y = view.title_bot + ui::sc(4);
        let line_h = (font_px * 1.45).ceil() as i32;
        for data in crate::desktop::widget_data::lines(view.kind) {
            if y + line_h > rect.bottom - ui::sc(4) { break; }
            // the clock's first line is the time itself: bigger
            let px = if view.kind == Kind::Clock && y == view.title_bot + ui::sc(4) { font_px * 2.0 } else { font_px };
            let this_h = if px > font_px { (px * 1.3).ceil() as i32 } else { line_h };
            if y + this_h > rect.bottom - ui::sc(4) { break; }
            if let Some((lbl, lw, lh, _, pad)) = ensure_label(&data.text, (rect.right - rect.left - ui::sc(28)).max(24), px, 1) {
                GdipDrawImageRectI(g, lbl as *mut GpImage, rect.left + ui::sc(14), y - pad, lw, lh);
            }
            y += this_h;
            if let Some(pct) = data.bar {
                let track = RECT { left: rect.left + ui::sc(14), top: y - ui::sc(5), right: rect.right - ui::sc(14), bottom: y - ui::sc(2) };
                draw_rounded_rect(g, track, 1.5, 0x33FF_FFFF, None);
                let w = (track.right - track.left) * pct as i32 / 100;
                if w > 0 {
                    draw_rounded_rect(g, RECT { right: track.left + w, ..track }, 1.5, argb(220, hue), None);
                }
                y += ui::sc(4);
            }
        }
        // resize grip: three dots in the bottom-right corner
        for i in 0..3 {
            let d = ui::sc(3);
            let dot = RECT {
                left: rect.right - ui::sc(10) - i * ui::sc(6),
                top: rect.bottom - ui::sc(8),
                right: rect.right - ui::sc(10) - i * ui::sc(6) + d,
                bottom: rect.bottom - ui::sc(8) + d,
            };
            draw_rounded_rect(g, dot, 1.5, argb(160, hue), None);
        }
    }
}
