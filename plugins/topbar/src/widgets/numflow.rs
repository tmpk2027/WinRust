//! NumberFlow rolling digits for widget readings ("CPU 42%", "RAM 7%"): when the number changes,
//! the changed digits roll to their new value over 360 ms while the label and unit sit still.
//! At rest (and with Windows' animation effects off) the pill draws exactly the plain text it
//! always did, so the layout the bar latched never moves.

use super::*;
use std::cell::RefCell;

const ROLL_MS: u64 = 360;

thread_local! {
    // per reading (label + unit): the value shown, the value it is rolling from, and when it changed
    static ROLL: RefCell<Vec<(String, i64, i64, u64)>> = const { RefCell::new(Vec::new()) };
}

/// Splits "CPU -42%" into ("CPU ", -42, "%"); None when there is not exactly one number in it.
fn split_number(s: &str) -> Option<(&str, i64, &str)> {
    let bytes = s.as_bytes();
    let start = bytes.iter().position(|b| b.is_ascii_digit())?;
    let start = if start > 0 && bytes[start - 1] == b'-' { start - 1 } else { start };
    let end = start + s[start..].trim_start_matches('-').chars().take_while(|c| c.is_ascii_digit()).map(char::len_utf8).sum::<usize>()
        + usize::from(bytes[start] == b'-');
    let (prefix, rest) = s.split_at(start);
    let (num, suffix) = rest.split_at(end - start);
    if suffix.bytes().any(|b| b.is_ascii_digit()) { return None; }
    Some((prefix, num.parse().ok()?, suffix))
}

/// The ground under a widget pill. In Colour glow the NumberFlow pill gets a pastel iridescent
/// halo and a brighter top edge (the reference video's 68% in its iridescent ring), still on the
/// deep-black card; other styles keep exactly the ground they had.
pub(super) unsafe fn pill_ground(dc: HDC, r: RECT, pill: u32, glass: bool, alpha: u8) {
    unsafe {
        if glow_style() {
            let (pr, pg, pb) = winrust_common::ui_anim::pastel_glass(winrust_common::style::flow_phase());
            let halo = mix(pal().bg, rgb(pr, pg, pb), 0.45);
            fill(dc, RECT { left: r.left - 1, top: r.top - 1, right: r.right + 1, bottom: r.bottom + 1 }, halo, sc(10));
            fill(dc, r, pill, sc(8));
            fill(dc, RECT { left: r.left + sc(6), top: r.top, right: r.right - sc(6), bottom: r.top + 1 }, mix(pill, rgb(pr, pg, pb), 0.8), 0);
        } else if glass {
            crate::mac::wash(dc, r, 0.1, sc(8));
        } else if alpha == 255 {
            fill(dc, r, pill, sc(8));
        }
    }
}

/// Paints one widget pill's text in `r`; `pill` is the colour under it, for fading glyphs.
pub(super) unsafe fn paint(dc: HDC, f: HFONT, s: &str, r: RECT, pill: u32) {
    let plain = |dc: HDC| unsafe { text(dc, s, r, pal().text, DT_CENTER) };
    if !winrust_common::motion::enabled() {
        return plain(dc);
    }
    let Some((prefix, value, suffix)) = split_number(s) else { return plain(dc) };
    let key = format!("{prefix}\u{1}{suffix}");
    let now = now_ms();
    let (from, t) = ROLL.with_borrow_mut(|roll| {
        match roll.iter_mut().find(|(k, ..)| *k == key) {
            Some(e) if e.1 != value => {
                *e = (key, value, e.1, now);
                (e.2, 0.0)
            }
            Some(e) => (e.2, now.saturating_sub(e.3) as f32 / ROLL_MS as f32),
            None => {
                roll.push((key, value, value, now));
                (value, 1.0)
            }
        }
    });
    if t >= 1.0 || from == value {
        return plain(dc);
    }
    BUSY.set(true); // keep the painter coming until the digits land
    let slots = winrust_common::ui_anim::digit_roll(from, value, t);
    let cell = text_size(dc, f, "0").0.max(text_size(dc, f, "8").0).max(1);
    let (pw, sw) = (text_size(dc, f, prefix).0, text_size(dc, f, suffix).0);
    let total = pw + cell * slots.len() as i32 + sw;
    if total > r.right - r.left {
        return plain(dc);
    }
    let mut x = r.left + (r.right - r.left - total) / 2;
    let h = (r.bottom - r.top) as f32;
    unsafe {
        text(dc, prefix, RECT { left: x, right: x + pw, ..r }, pal().text, DT_LEFT);
        x += pw;
        for slot in &slots {
            for (ch, dy, alpha) in [(slot.prev_ch, slot.prev_dy, slot.prev_alpha), (slot.ch, slot.dy, slot.alpha)] {
                if ch != ' ' && alpha > 0.01 {
                    let off = (dy * h * 0.45) as i32;
                    let cell_r = RECT { left: x, top: r.top + off, right: x + cell, bottom: r.bottom + off };
                    text(dc, &ch.to_string(), cell_r, mix(pill, pal().text, alpha), DT_CENTER);
                }
            }
            x += cell;
        }
        text(dc, suffix, RECT { left: x, right: x + sw, ..r }, pal().text, DT_LEFT);
    }
}

#[cfg(test)]
mod tests {
    use super::split_number;

    #[test]
    fn one_number_splits_out_of_a_reading() {
        assert_eq!(split_number("CPU 42%"), Some(("CPU ", 42, "%")));
        assert_eq!(split_number("RAM 7%"), Some(("RAM ", 7, "%")));
        assert_eq!(split_number("-3.5"), None, "a decimal is not one integer");
        assert_eq!(split_number("12:30"), None, "two numbers stay plain");
        assert_eq!(split_number("no number"), None);
        assert_eq!(split_number("temp -5\u{b0}"), Some(("temp ", -5, "\u{b0}")));
    }
}
