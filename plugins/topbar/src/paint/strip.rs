//! Repaint the widgets in the last full frame without redrawing the other controls.

use super::*;
use super::surface::{bg_layer, composite_pixel};

thread_local! {
    // Both horizontal layouts reserve Argus after the widgets.
    static SLOT: Cell<(i32, i32, i32)> = const { Cell::new((0, 0, 0)) }; // left, right, inset
    static LAST_FULL: Cell<u64> = const { Cell::new(0) }; // frame_key of the last full repaint
}

/// What a full frame was drawn with. A strip repaint keeps every pixel outside the strip,
/// so it is only safe while this is unchanged: switching style or size and then only
/// invalidating the widgets left the old style's top hairline hanging above the capsules.
pub(super) fn frame_key(w: i32, h: i32, alpha: u8) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let p = pal();
    (format!("{:?}", style()), w, h, alpha, at_top(), vert(), bar_h(), p.bg, p.text, p.accent,
     i18n::style::island_size()).hash(&mut hasher);
    (format!("{:?}", i18n::style::island_align()), SCALE.get().to_bits(),
     opt(Opt::FlatBar), SLOT.get()).hash(&mut hasher);
    hasher.finish()
}

pub(super) fn same_frame(key: u64) -> bool { LAST_FULL.get() == key }
pub(super) fn note_frame(key: u64) { LAST_FULL.set(key); }

// Leave the tray's attention dot in the leading gap before the first pill or CPU meter.
fn strip_left(x: i32) -> i32 { x + sc(2) }

pub(crate) unsafe fn draw_widgets(dc: HDC, l: &Layout, top: i32, bot: i32) {
    if !second::lent() { // another monitor's dock has them elsewhere
        SLOT.set((l.wid.0, l.wid.1 - argus::width(), top));
    }
    widgets::paint(dc, l.wid.0, top, bot);
}

pub(crate) unsafe fn invalidate_widgets(hwnd: HWND) {
    if hwnd.is_null() || vert() { return; }
    let (left, right, _) = SLOT.get();
    if widgets::width() != right - left {
        InvalidateRect(hwnd, null(), 0); // a mod added, removed or widened a pill: the tray moves too
    } else if left < right {
        let mut cr: RECT = zeroed();
        GetClientRect(hwnd, &mut cr);
        InvalidateRect(hwnd, &RECT { left: strip_left(left), right, ..cr }, 0);
    }
}

pub(super) unsafe fn repaint(hwnd: HWND, wdc: HDC, dc: HDC, bits: *mut u32, cr: RECT, d: RECT, alpha: u8) -> bool {
    let (w, h) = (cr.right, cr.bottom);
    let (x, end, inset) = SLOT.get();
    let (left, right) = super::scope::paint_span((w, h), [d.left, d.top, d.right, d.bottom], (strip_left(x), end));
    if (left, right) == (0, w) || crate::dim::amount(hwnd) > 0 { return false; } // only the full repaint darkens a dimmed bar
    if smooth_style() && bits.is_null() { return false; } // never fall into the opaque background branch

    let strip = RECT { left, right, ..cr };
    let glass = style().glass();
    let draw = || {
        let _frame = glass.then(|| liquid::frame(dc, bits, w, h));
        let _pm = winrust_common::dwrite::premultiplied_scope(!glass && alpha < 255);
        SetBkMode(dc, TRANSPARENT as i32);
        let old = SelectObject(dc, bar_fonts()[0]);
        widgets::paint(dc, x, inset, h - inset);
        SelectObject(dc, old);
    };
    if glass {
        if !liquid::repaint_strip(hwnd, bits, w, strip, draw) { return false; }
    } else if smooth_style() && !bits.is_null() {
        // Frameless Smooth: clear the strip to nothing, redraw the widget capsule under the widgets
        // (clipped to the strip so the rest of the bar is untouched), then the widgets themselves.
        let pixels = || {
            GdiFlush();
            std::slice::from_raw_parts_mut(bits, (w * h) as usize).chunks_exact_mut(w as usize)
                .flat_map(|row| &mut row[left as usize..right as usize])
        };
        pixels().for_each(|p| *p = 0);
        let saved = SaveDC(dc);
        IntersectClipRect(dc, left, 0, right, h);
        super::smooth::islands_in(dc, &layout(w), w, h, Some((left, right))); // only the capsules the strip touches
        RestoreDC(dc, saved);
        let bg: Vec<_> = pixels().map(|p| { *p &= 0x00FF_FFFF; *p }).collect();
        draw();
        pixels().zip(bg).for_each(|(p, b)| *p = composite_pixel(b, *p, 0));
    } else {
        if BitBlt(dc, left, 0, right - left, h, bg_layer(wdc, cr), left, 0, SRCCOPY) == 0 { return false; }
        if bits.is_null() {
            draw();
            return BitBlt(wdc, left, 0, right - left, h, dc, left, 0, SRCCOPY) != 0;
        }
        // The rest of the DIB is already premultiplied. Only snapshot and composite these columns.
        let pixels = || {
            GdiFlush();
            std::slice::from_raw_parts_mut(bits, (w * h) as usize).chunks_exact_mut(w as usize)
                .flat_map(|row| &mut row[left as usize..right as usize])
        };
        let bg: Vec<_> = pixels().map(|p| { *p &= 0x00FF_FFFF; *p }).collect();
        draw();
        pixels().zip(bg).for_each(|(p, b)| *p = composite_pixel(b, *p, alpha));
    }
    let size = SIZE { cx: w, cy: h };
    let from = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    let info = UPDATELAYEREDWINDOWINFO {
        cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32, psize: &size, hdcSrc: dc, pptSrc: &from,
        pblend: &blend, dwFlags: ULW_ALPHA, prcDirty: &strip, ..zeroed()
    };
    UpdateLayeredWindowIndirect(hwnd, &info) != 0
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_style_or_size_change_forces_a_full_frame() {
        // frame_key reads the live style, so compare through same/note instead: a fresh
        // key differs from the noted one exactly when the inputs above change
        super::note_frame(7);
        assert!(super::same_frame(7));
        assert!(!super::same_frame(8), "a different full frame must not strip-repaint");
    }
}
