//! The Smooth family's island cards: the apps, the status group and the clock each sit on their own
//! rounded card with no outer frame around the bar (paint::bar presents the bar's own background
//! fully clear in these styles), the way fursonek/smooth splits its bar into floating islands.
//! Smooth paints glass cards; Colour glow paints deep-black cards with an iridescent light slowly running
//! round each rim. Pure paint: layout and hit testing stay the bar's own, so nothing moves when the
//! style changes.
use super::*;
use windows_sys::Win32::Graphics::GdiPlus::{GdipCreatePen1, GdipDeleteGraphics, GdipDeletePen, GdipDrawLine, GdipSetPenEndCap, GdipSetPenStartCap, LineCapRound, UnitPixel};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;

/// One full trip of the coloured light round a card, ms: slow enough not to nag the eye.
const FLOW_MS: u64 = 7000;
/// How often the rim is repainted while it flows (bar_timer 51): 10 fps is plenty for a slow light.
pub(crate) const FLOW_STEP_MS: u32 = 100;

/// The island cards behind the bar's groups, drawn before any content.
pub(super) unsafe fn islands(dc: HDC, l: &Layout, w: i32, h: i32) {
    if !smooth_style() {
        return;
    }
    // The bar is 8 px taller in this style (geometry::bar_h): the cards keep 5 px of air to the bar's
    // edges and the icons a full button inset inside the card, so no icon touches a rounded corner.
    let (top, bot) = (sc(5), h - sc(5));
    let card = |left: i32, right: i32| {
        if right - left > sc(24) {
            let r = RECT { left, top, right, bottom: bot };
            if glow_style() {
                // deep-black frosted card, near opaque so white text stays readable on any wallpaper
                mac::fill_round(dc, left as f32, top as f32, (right - left) as f32, (bot - top) as f32, sc(18) as f32, rgb(8, 8, 10), 0.90);
                mac::wash(dc, RECT { left: left + sc(1), top: top + sc(1), right: right - sc(1), bottom: top + sc(2) }, 0.10, sc(1));
                flow_rim(dc, r, sc(18) as f32);
            } else {
                mac::wash(dc, r, 0.14, sc(18)); // the glass card (a touch stronger: no outer frame behind it)
                // a soft top highlight, one step in: the island's rim catching the light
                mac::wash(dc, RECT { left: left + sc(1), top: top + sc(1), right: right - sc(1), bottom: top + sc(2) }, 0.16, sc(1));
            }
        }
    };
    card(sc(5), l.apps.0 - sc(8)); // Start and the apps
    card(l.apps.0 - sc(2), l.sys.1 + sc(2)); // tray, widget pills, language, wifi, volume, battery
    card(l.power.0 - sc(2), (l.clock.1 + sc(5)).min(w - sc(5))); // power keys and the clock
}

/// Whether the rim light should be moving now: Colour glow, horizontal bar, animations on, bar shown
/// and no fullscreen app in front. Otherwise the rim is a still coloured line and no timer runs.
pub(crate) unsafe fn flowing(hwnd: HWND) -> bool {
    glow_style() && !vert() && winrust_common::motion::enabled() && IsWindowVisible(hwnd) != 0 && !FULLSCREEN.load(Relaxed) && crate::display_on() && !crate::settling()
}

/// The card's rim: a faint iridescent line all round, plus (while flowing) a brighter head with a fading
/// tail travelling round it. Only the rim is drawn; the card fill under it is already painted.
unsafe fn flow_rim(dc: HDC, r: RECT, rad: f32) {
    let (x, y) = (r.left as f32 + 0.5, r.top as f32 + 0.5);
    let (w, h) = ((r.right - r.left) as f32 - 1.0, (r.bottom - r.top) as f32 - 1.0);
    if w < 8.0 || h < 8.0 {
        return;
    }
    let g = mac::canvas(dc);
    if g.is_null() {
        return;
    }
    // hidden bars get no timer (flowing()) and a fullscreen app freezes the phase outright,
    // so the rim never animates where nobody can see it or over a game
    let phase = if winrust_common::motion::enabled() && !FULLSCREEN.load(Relaxed) {
        (GetTickCount64() % FLOW_MS) as f32 / FLOW_MS as f32
    } else {
        -1.0 // animations off: the still coloured line only
    };
    const N: usize = 80; // rim segments; only the lit tail (about a fifth) is stroked bright, with a pastel halo under it
    let pts: Vec<(f32, f32)> = (0..=N).map(|i| rim_point(x, y, w, h, rad, i as f32 / N as f32)).collect();
    for i in 0..N {
        let t = (i as f32 + 0.5) / N as f32;
        // distance behind the head, wrapping round: 0 at the head, growing along the tail
        let behind = if phase < 0.0 { 1.0 } else { (phase - t).rem_euclid(1.0) };
        // Liquid Glass rim: alpha, width and refraction from one rule; the top edge catches more
        // light, and the head is pulled toward the centre so the rim bends like through glass.
        let topness = 1.0 - ((pts[i].1 - y) / h).clamp(0.0, 1.0);
        let (a, width, refract) = winrust_common::ui_anim::glass_edge(behind, topness);
        let pull = |p: (f32, f32)| {
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            let (dx, dy) = (cx - p.0, cy - p.1);
            let len = (dx * dx + dy * dy).sqrt().max(0.001);
            (p.0 + dx / len * refract * 0.4, p.1 + dy / len * refract * 0.4)
        };
        let (p0, p1) = (pull(pts[i]), pull(pts[i + 1]));
        if behind < 0.20 {
            // pastel liquid-glass halo under the travelling head: wider and softer than the rim
            // itself, so the edge refracts like the reference video without glaring on black
            let (pr, pg, pb) = winrust_common::ui_anim::pastel_glass(t - phase.max(0.0));
            let mut halo = null_mut();
            GdipCreatePen1(mac_argb(rgb(pr, pg, pb), a * 0.32), width + 3.0, UnitPixel, &mut halo);
            if !halo.is_null() {
                GdipSetPenStartCap(halo, LineCapRound);
                GdipSetPenEndCap(halo, LineCapRound);
                GdipDrawLine(g, halo, p0.0, p0.1, p1.0, p1.1);
                GdipDeletePen(halo);
            }
        }
        let mut pen = null_mut();
        GdipCreatePen1(mac_argb(rim_colour(t - phase.max(0.0)), a), width, UnitPixel, &mut pen);
        if pen.is_null() {
            continue;
        }
        GdipSetPenStartCap(pen, LineCapRound);
        GdipSetPenEndCap(pen, LineCapRound);
        GdipDrawLine(g, pen, p0.0, p0.1, p1.0, p1.1);
        GdipDeletePen(pen);
    }
    GdipDeleteGraphics(g);
}

/// The dnd drop indicator: while a button is dragged, a pastel iridescent line marks the slot
/// edge it would land on (the neighbours already glide apart), so the landing place is visible
/// before the drop instead of guessed from the gap. Nothing when it would land back home.
pub(super) unsafe fn drop_line(dc: HDC, l: &Layout, button: &DragButton, cur_x: i32, top: i32, bot: i32) {
    let n = primary_n() as i32;
    let from = (1..n).find(|&i| button_key(i).as_ref() == Some(button));
    let target = (1..n).min_by_key(|&i| (l.btn_pos(i) + l.btn_width(i) / 2 - cur_x).abs());
    let (Some(from), Some(target)) = (from, target) else { return };
    if target == from {
        return;
    }
    let x = if target > from { l.btn_pos(target) + l.btn_width(target) + l.gap / 2 } else { l.btn_pos(target) - l.gap / 2 };
    let (pr, pg, pb) = winrust_common::ui_anim::pastel_glass(winrust_common::style::flow_phase());
    let w = sc(3).max(2);
    unsafe { fill(dc, RECT { left: x - w / 2, top: top + sc(4), right: x - w / 2 + w, bottom: bot - sc(4) }, rgb(pr, pg, pb), w) };
}

/// COLORREF + alpha as GDI+ ARGB (mac::argb is private to that module).
fn mac_argb(c: u32, a: f32) -> u32 {
    ((a.clamp(0.0, 1.0) * 255.0).round() as u32) << 24 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255)
}

/// The point at fraction `t` (0..1, clockwise from the top-left corner's arc start) of a rounded
/// rectangle's rim, by arc length, so the light travels at an even speed round corners and straights.
fn rim_point(x: f32, y: f32, w: f32, h: f32, rad: f32, t: f32) -> (f32, f32) {
    let r = rad.min(w / 2.0).min(h / 2.0).max(0.0);
    let (sx, sy) = ((w - 2.0 * r).max(0.0), (h - 2.0 * r).max(0.0)); // straight runs
    let arc = std::f32::consts::FRAC_PI_2 * r;
    let total = 2.0 * sx + 2.0 * sy + 4.0 * arc;
    if total <= 0.0 {
        return (x, y);
    }
    let mut d = t.rem_euclid(1.0) * total;
    // top straight, left to right
    if d < sx {
        return (x + r + d, y);
    }
    d -= sx;
    // top-right arc
    if d < arc {
        let a = -std::f32::consts::FRAC_PI_2 + d / r.max(0.001);
        return (x + w - r + r * a.cos(), y + r + r * a.sin());
    }
    d -= arc;
    // right straight, top to bottom
    if d < sy {
        return (x + w, y + r + d);
    }
    d -= sy;
    // bottom-right arc
    if d < arc {
        let a = d / r.max(0.001);
        return (x + w - r + r * a.cos(), y + h - r + r * a.sin());
    }
    d -= arc;
    // bottom straight, right to left
    if d < sx {
        return (x + w - r - d, y + h);
    }
    d -= sx;
    // bottom-left arc
    if d < arc {
        let a = std::f32::consts::FRAC_PI_2 + d / r.max(0.001);
        return (x + r + r * a.cos(), y + h - r + r * a.sin());
    }
    d -= arc;
    // left straight, bottom to top
    if d < sy {
        return (x, y + h - r - d);
    }
    d -= sy;
    // top-left arc
    let a = std::f32::consts::PI + d / r.max(0.001);
    (x + r + r * a.cos(), y + r + r * a.sin())
}

/// The rim's iridescent colour at fraction `t` round the card: cyan -> violet -> magenta -> orange
/// -> cyan, blended smoothly. The caller offsets `t` by the flow phase, so the colours travel with
/// the light instead of sitting fixed on the card.
fn rim_colour(t: f32) -> u32 { winrust_common::style::flow_colour(t) }

#[cfg(test)]
mod tests {
    use super::{rim_colour, rim_point};
    use crate::rgb;

    #[test]
    fn rim_point_walks_the_rounded_rectangle() {
        let (x, y, w, h, r) = (10.0, 5.0, 200.0, 46.0, 18.0);
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.6 && (a.1 - b.1).abs() < 0.6;
        assert!(near(rim_point(x, y, w, h, r, 0.0), (x + r, y))); // top straight starts after the corner
        // every sampled point stays on the rim's bounding box
        for i in 0..=200 {
            let (px, py) = rim_point(x, y, w, h, r, i as f32 / 200.0);
            assert!(px >= x - 0.01 && px <= x + w + 0.01 && py >= y - 0.01 && py <= y + h + 0.01, "{i}: {px},{py}");
        }
        // the iridescent rim starts cyan, wraps seamlessly, and passes violet a quarter round
        assert_eq!(rim_colour(0.0), rgb(45, 212, 255));
        assert_eq!(rim_colour(1.0), rim_colour(0.0));
        assert_eq!(rim_colour(0.25), rgb(139, 92, 246));
        // a full turn comes back to the start
        assert!(near(rim_point(x, y, w, h, r, 1.0), rim_point(x, y, w, h, r, 0.0)));
    }
}
