//! The bar's general background (every style without a look of its own): the frosted look, a glow fading in under
//! the edge, or, with the Flat bar option, a plain fill. No edge hairline: a 1 px dark line across the whole bar
//! read as a black line above the taskbar.

use super::*;

/// The colour of row `y` of a horizontal bar: `lit` at its first row, fading to `bg` over `ramp` rows; `bg` when flat.
pub(super) fn glow_row(y: i32, ramp: i32, lit: u32, bg: u32, flat: bool) -> u32 {
    if flat {
        return bg;
    }
    mix(lit, bg, (y as f32 / ramp.max(1) as f32).min(1.0))
}

/// Paints the general bar background over `cr`; `flat` leaves out the glow.
pub(crate) unsafe fn frosted_layer(dc: HDC, cr: RECT, flat: bool) {
    let h = cr.bottom;
    let lit = mix(pal().bg, pal().text, 0.045);
    if vert() {
        // lit from the edge facing the screen centre, fading toward the screen edge
        let left = i18n::style::side() == i18n::style::Side::Left;
        for x in 0..cr.right {
            let d = if left { cr.right - 1 - x } else { x };
            fill(dc, RECT { left: x, top: 0, right: x + 1, bottom: h }, glow_row(d, sc(18), lit, pal().bg, flat), 0);
        }
    } else {
        // a top bar is lit from below (its screen-centre edge), a bottom bar from above
        for y in 0..h {
            let d = if at_top() { h - 1 - y } else { y };
            fill(dc, RECT { left: 0, top: y, right: cr.right, bottom: y + 1 }, glow_row(d, sc(18), lit, pal().bg, flat), 0);
        }
    }
    winrust_common::style::backdrop(dc, cr, sc(100) as f32 / 100.0);
}

#[cfg(test)]
mod tests {
    use super::glow_row;

    const LIT: u32 = 0x002B_2B2B;
    const BG: u32 = 0x0020_2020;

    #[test]
    fn flat_rows_are_the_background() {
        assert!((0..40).all(|y| glow_row(y, 18, LIT, BG, true) == BG));
    }

    #[test]
    fn frosted_top_row_is_lit_and_fades_to_bg() {
        assert_eq!(glow_row(0, 18, LIT, BG, false), LIT);
        assert_eq!(glow_row(18, 18, LIT, BG, false), BG);
        assert_eq!(glow_row(30, 18, LIT, BG, false), BG);
        let mid = glow_row(9, 18, LIT, BG, false);
        assert!(mid != LIT && mid != BG); // still fading half way down the ramp
    }
}
