//! Hover/click feedback for bar elements: the icon or text itself grows, no background.
//! (split out of anim.rs; shares its items through `super::*`).

use super::*;

/// How much a bar element's own content (icon or text, never a background) grows:
/// 1.5× under the pointer, a little more at the click, easing back. The layout
/// never moves, so the grown content may spill past its cell and its capsule;
/// neighbours stay exactly where they were.
pub(crate) fn grow_scale(hover: f32, press: f32) -> f32 {
    1.0 + 0.5 * hover.clamp(0.0, 1.0) + 0.15 * press.clamp(0.0, 1.0)
}

/// An app icon's hover grow: in Dock mode the magnification switch governs it (off keeps
/// only the click press), everywhere else the bar's usual 1.5x hover.
pub(crate) fn dock_grow(hover: f32, press: f32) -> f32 {
    if i18n::style::bar_mode() == i18n::style::BarMode::Dock && !i18n::style::dock_magnify_on() {
        1.0 + 0.15 * press.clamp(0.0, 1.0)
    } else {
        grow_scale(hover, press)
    }
}

/// The button index the pinned/running separator stands before, if the two groups are
/// contiguous (Start excluded). Dock mode only: islands/taskbar keep their own grouping.
pub(crate) fn pinned_separator_at() -> Option<usize> {
    if i18n::style::bar_mode() != i18n::style::BarMode::Dock {
        return None;
    }
    let pinned: Vec<bool> = BTNS.with_borrow(|b| b.iter().take(PRIMARY_N.get()).skip(1).map(|b| b.pin.is_some()).collect());
    i18n::style::pinned_separator(&pinned).map(|i| i + 1)
}

/// `grow_scale` for element `key` with its eased hover value `hover` (0..1).
pub(crate) unsafe fn press_scale(key: i32, hover: f32) -> f32 {
    grow_scale(hover, press_t(key))
}

/// `r` grown by `scale` around its centre: the box a grown text is drawn in, so it is not
/// ellipsised back into its cell.
pub(crate) fn expand(r: RECT, scale: f32) -> RECT {
    let (cx, cy) = ((r.left + r.right) as f32 / 2.0, (r.top + r.bottom) as f32 / 2.0);
    let (w, h) = ((r.right - r.left) as f32 * scale / 2.0, (r.bottom - r.top) as f32 * scale / 2.0);
    RECT { left: (cx - w).round() as i32, top: (cy - h).round() as i32, right: (cx + w).round() as i32, bottom: (cy + h).round() as i32 }
}

/// `r` grown by `scale` from its left edge (vertically centred): for left-aligned text,
/// which must not slide left over its icon as it grows.
pub(crate) fn expand_left(r: RECT, scale: f32) -> RECT {
    let e = expand(r, scale);
    RECT { left: r.left, right: r.left + (e.right - e.left), ..e }
}

/// `base` at `scale` times its size, for a grown glyph or text. Cached by what the font is
/// (height, weight, italic, face — a freed handle may be reused for another font) and a coarse
/// scale bucket, so a press animation reuses a handful of fonts instead of making one per frame.
pub(crate) unsafe fn scaled_font(base: HFONT, scale: f32) -> HFONT {
    if base.is_null() || scale <= 1.01 {
        return base;
    }
    let mut lf: LOGFONTW = zeroed();
    if GetObjectW(base, size_of::<LOGFONTW>() as i32, &mut lf as *mut _ as *mut _) < size_of::<LOGFONTW>() as i32 {
        return base;
    }
    thread_local! {
        static CACHE: RefCell<Vec<((i32, i32, u8, [u16; 32]), i32, HFONT)>> = const { RefCell::new(Vec::new()) };
    }
    let (key, bucket) = ((lf.lfHeight, lf.lfWeight, lf.lfItalic, lf.lfFaceName), (scale * 50.0).round() as i32);
    CACHE.with_borrow_mut(|cache| {
        if let Some(&(_, _, f)) = cache.iter().find(|&&(k, s, _)| k == key && s == bucket) {
            return f;
        }
        lf.lfHeight = (lf.lfHeight as f32 * scale).round() as i32;
        if lf.lfWidth != 0 {
            lf.lfWidth = (lf.lfWidth as f32 * scale).round() as i32;
        }
        let f = CreateFontIndirectW(&lf);
        if f.is_null() {
            return base;
        }
        if cache.len() >= 64 {
            DeleteObject(cache.remove(0).2);
        }
        cache.push((key, bucket, f));
        f
    })
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_click_grows_the_content_and_never_shrinks_it() {
        assert_eq!(grow_scale(0.0, 0.0), 1.0);
        assert!((grow_scale(1.0, 0.0) - 1.5).abs() < 0.001, "hover alone is one and a half times");
        assert!((grow_scale(1.0, 1.0) - 1.65).abs() < 0.001, "the click peaks a little past the hover");
        assert_eq!(grow_scale(2.0, 2.0), grow_scale(1.0, 1.0), "clamped");
        assert_eq!(grow_scale(-1.0, -1.0), 1.0);
        let r = expand(RECT { left: 100, top: 10, right: 140, bottom: 50 }, 1.5);
        assert_eq!((r.left, r.top, r.right, r.bottom), (90, 0, 150, 60), "grown around the centre");
        let l = expand_left(RECT { left: 100, top: 10, right: 140, bottom: 50 }, 1.5);
        assert_eq!((l.left, l.right), (100, 160), "left-aligned text keeps its left edge");
    }

}
