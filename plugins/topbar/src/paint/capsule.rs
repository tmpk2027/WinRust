//! One Smooth capsule surface, shared by the bars and the panels: the span arithmetic that
//! keeps neighbouring capsules apart, the deep-black/glass fill and the flowing rim.
//! (split out of smooth.rs; shares its items through `super::*`).

use super::*;
use windows_sys::Win32::Graphics::GdiPlus::{GdipCreatePen1, GdipDeleteGraphics, GdipDeletePen, GdipDrawLine, GdipSetPenColor, GdipSetPenEndCap, GdipSetPenStartCap, GdipSetPenWidth, LineCapRound, UnitPixel};

/// Capsule spans for ordered content spans along one axis: each grows by `pad`, then neighbours
/// closer than `min_gap` give back their padding and, if still too close, shrink into their own
/// content (never below `min_w`) until the gap is clear. Crowded bars therefore keep separate
/// capsules instead of merging, and no capsule ever covers the next group's content.
pub(crate) fn capsule_spans(content: &[(i32, i32)], pad: i32, min_gap: i32, min_w: i32, lo: i32, hi: i32) -> Vec<(i32, i32)> {
    let mut spans: Vec<(i32, i32)> = content.iter().filter(|&&(a, b)| b > a).map(|&(a, b)| ((a - pad).max(lo), (b + pad).min(hi))).collect();
    let kept: Vec<(i32, i32)> = content.iter().copied().filter(|&(a, b)| b > a).collect();
    for i in 1..spans.len() {
        let need = min_gap - (spans[i].0 - spans[i - 1].1);
        if need <= 0 {
            continue;
        }
        // split the shortfall: the left capsule gives half, the right one the rest, each bounded
        // by keeping `min_w` of itself (or its whole content, when that is narrower)
        let left_room = (spans[i - 1].1 - (kept[i - 1].0 + min_w.min(kept[i - 1].1 - kept[i - 1].0))).max(0);
        let right_room = ((kept[i].1 - min_w.min(kept[i].1 - kept[i].0)) - spans[i].0).max(0);
        let give = (need / 2).min(left_room);
        spans[i - 1].1 -= give;
        spans[i].0 += (need - give).min(right_room);
        if spans[i].0 - spans[i - 1].1 < min_gap {
            // truly crowded (the row is squeezed to fit): split what room there is at the
            // midpoint between the two contents, so capsules still never overlap or swap order
            let mid = (kept[i - 1].1 + kept[i].0) / 2;
            spans[i - 1].1 = spans[i - 1].1.min(mid - min_gap / 2).max(kept[i - 1].0 + 1);
            spans[i].0 = spans[i].0.max(spans[i - 1].1 + 1).min(kept[i].1 - 1);
        }
    }
    spans.retain(|&(a, b)| b - a >= 8);
    spans
}

/// Merge spans that stand within `max_gap` of each other into one cluster each; a detached
/// span (the gear while the row is centred) stays its own cluster instead of stretching one
/// capsule over the empty bar between them. Pure: sorted output, contents untouched.
pub(crate) fn cluster_spans(spans: &[(i32, i32)], max_gap: i32) -> Vec<(i32, i32)> {
    let mut sorted: Vec<(i32, i32)> = spans.iter().copied().filter(|&(a, b)| b > a).collect();
    sorted.sort_unstable();
    let mut out: Vec<(i32, i32)> = Vec::new();
    for span in sorted {
        match out.last_mut() {
            Some(last) if span.0 - last.1 <= max_gap => last.1 = last.1.max(span.1),
            _ => out.push(span),
        }
    }
    out
}

/// A secondary bar's button row as capsule content: Start (button 0) its own span, the apps
/// one span from the first to the last, whichever of them the bar actually shows. Pure.
pub(crate) fn row_groups(list: &[usize], slots: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let span = |s: usize| slots.get(s).map(|&(x, w)| (x, x + w));
    let mut out = Vec::new();
    if let Some(start) = list.iter().position(|&i| i == 0).and_then(span) {
        out.push(start);
    }
    let apps: Vec<usize> = list.iter().enumerate().filter(|&(_, &i)| i != 0).map(|(s, _)| s).collect();
    if let (Some(first), Some(last)) = (apps.first().and_then(|&s| span(s)), apps.last().and_then(|&s| span(s))) {
        out.push((first.0, last.1));
    }
    out
}

/// One capsule: deep black with the flowing iridescent rim in Colour glow, dark glass with a
/// faint rim and a top highlight in Smooth. `rad` is capped at half the shorter side (a pill).
pub(crate) unsafe fn capsule(dc: HDC, r: RECT, rad: i32) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w < 8 || h < 8 {
        return;
    }
    let rad = rad.min(w / 2).min(h / 2).max(2);
    if glow_style() {
        // near opaque so white text stays readable on any wallpaper
        mac::fill_round(dc, r.left as f32, r.top as f32, w as f32, h as f32, rad as f32, rgb(8, 8, 10), 0.92);
        mac::wash(dc, RECT { left: r.left + sc(1), top: r.top + sc(1), right: r.right - sc(1), bottom: r.top + sc(2) }, 0.10, sc(1));
        flow_rim(dc, r, rad as f32, true);
    } else {
        // dark glass: a solid-enough tint (the bar behind is clear, so a faint wash alone
        // vanished on light wallpaper) under a glass wash and a rim catching the light
        mac::fill_round(dc, r.left as f32, r.top as f32, w as f32, h as f32, rad as f32, pal().bg, 0.82);
        mac::wash(dc, r, 0.10, rad);
        mac::wash(dc, RECT { left: r.left + sc(1), top: r.top + sc(1), right: r.right - sc(1), bottom: r.top + sc(2) }, 0.16, sc(1));
        flow_rim(dc, r, rad as f32, false);
    }
}

/// A flyout/menu panel's capsule ground (the rim is drawn by `panel_rim` after the style's
/// backdrop tint, so the tint stays under the light instead of washing it out).
pub(crate) unsafe fn panel_capsule(dc: HDC, r: RECT, rad: i32) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w < 8 || h < 8 {
        return;
    }
    let rad = rad.min(w / 2).min(h / 2).max(2);
    if glow_style() {
        mac::fill_round(dc, r.left as f32, r.top as f32, w as f32, h as f32, rad as f32, rgb(8, 8, 10), 0.97);
    } else {
        mac::fill_round(dc, r.left as f32, r.top as f32, w as f32, h as f32, rad as f32, pal().bg, 0.94);
        mac::wash(dc, r, 0.06, rad);
    }
    mac::wash(dc, RECT { left: r.left + sc(2), top: r.top + sc(1), right: r.right - sc(2), bottom: r.top + sc(2) }, 0.12, sc(1));
}

pub(crate) unsafe fn panel_rim(dc: HDC, r: RECT, rad: i32) {
    let rad = rad.min((r.right - r.left) / 2).min((r.bottom - r.top) / 2).max(2);
    flow_rim(dc, r, rad as f32, glow_style());
}

/// A popup's whole capsule surface in one call, for panels with no backdrop tint between the
/// ground and the rim (tooltips, the screenshot notice, window previews).
pub(crate) unsafe fn panel_surface(dc: HDC, r: RECT, rad: i32) {
    panel_capsule(dc, r, rad);
    panel_rim(dc, r, rad);
}

/// The capsule's rim. In Colour glow: a faint iridescent line all round, plus (while flowing) a
/// brighter head with a fading tail travelling round it. In Smooth: the same walk in a faint
/// silver, still. Only the rim is drawn; the fill under it is already painted.
unsafe fn flow_rim(dc: HDC, r: RECT, rad: f32, glow: bool) {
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
    let phase = if glow && winrust_common::motion::enabled() && !FULLSCREEN.load(Relaxed) {
        // the shared flow period and phase, so the rim stays in step with the drop line,
        // the number pills and every other glowing surface instead of drifting against them
        winrust_common::style::flow_phase()
    } else {
        -1.0 // animations off (or Smooth): the still line only
    };
    // segments by perimeter, capped: a clock capsule needs fewer than the whole app row, and
    // seven capsules at a flat 80 each cost more pens per frame than the three old cards did
    let n = (((2.0 * (w + h)) / 20.0) as usize).clamp(40, 88);
    let pts: Vec<(f32, f32)> = (0..=n).map(|i| rim_point(x, y, w, h, rad, i as f32 / n as f32)).collect();
    // One pen (and one halo pen) for the whole rim, recoloured per segment: creating and
    // deleting a GDI+ pen per segment per capsule per frame was the flow's main cost and
    // hitched the ~30 fps repaint. Colour/width setters are the cheap path (backdrop.rs).
    let (mut pen, mut halo) = (null_mut(), null_mut());
    GdipCreatePen1(0, 1.0, UnitPixel, &mut pen);
    GdipCreatePen1(0, 1.0, UnitPixel, &mut halo);
    for p in [pen, halo] {
        if !p.is_null() {
            GdipSetPenStartCap(p, LineCapRound);
            GdipSetPenEndCap(p, LineCapRound);
        }
    }
    for i in 0..n {
        let t = (i as f32 + 0.5) / n as f32;
        // distance behind the head, wrapping round: 0 at the head, growing along the tail
        let behind = if phase < 0.0 { 1.0 } else { (phase - t).rem_euclid(1.0) };
        // Liquid Glass rim: alpha, width and refraction from one rule; the top edge catches more
        // light, and the head is pulled toward the centre so the rim bends like through glass.
        let topness = 1.0 - ((pts[i].1 - y) / h).clamp(0.0, 1.0);
        let (a, width, refract) = winrust_common::ui_anim::glass_edge(behind, topness);
        let (a, width) = if glow { (a, width) } else { (a * 0.55, width.min(1.2)) };
        let pull = |p: (f32, f32)| {
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            let (dx, dy) = (cx - p.0, cy - p.1);
            let len = (dx * dx + dy * dy).sqrt().max(0.001);
            (p.0 + dx / len * refract * 0.4, p.1 + dy / len * refract * 0.4)
        };
        let (p0, p1) = (pull(pts[i]), pull(pts[i + 1]));
        if glow && behind < 0.20 && !halo.is_null() {
            // pastel liquid-glass halo under the travelling head: wider and softer than the rim
            // itself, so the edge refracts like the reference video without glaring on black
            let (pr, pg, pb) = winrust_common::ui_anim::pastel_glass(t - phase.max(0.0));
            GdipSetPenColor(halo, mac_argb(rgb(pr, pg, pb), a * 0.32));
            GdipSetPenWidth(halo, width + 3.0);
            GdipDrawLine(g, halo, p0.0, p0.1, p1.0, p1.1);
        }
        if pen.is_null() {
            continue;
        }
        let colour = if glow { rim_colour(t - phase.max(0.0)) } else { mix(pal().line, pal().text, 0.35) };
        GdipSetPenColor(pen, mac_argb(colour, a));
        GdipSetPenWidth(pen, width);
        GdipDrawLine(g, pen, p0.0, p0.1, p1.0, p1.1);
    }
    if !pen.is_null() { GdipDeletePen(pen); }
    if !halo.is_null() { GdipDeletePen(halo); }
    GdipDeleteGraphics(g);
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
        let a = std::f32::consts::PI + d / r.max(0.001);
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
    use super::{capsule_spans, cluster_spans, rim_colour, rim_point, row_groups};
    use crate::rgb;

    #[test]
    fn capsules_keep_a_clear_gap_without_moving_content() {
        // roomy groups keep their padding; empty groups leave nothing
        assert_eq!(capsule_spans(&[(100, 200), (300, 300), (400, 460)], 6, 10, 28, 4, 1000), vec![(94, 206), (394, 466)]);
        // adjacent groups (4 px button gap, tray touching widgets): capsules shrink into the
        // buttons' air until 10 px of clear bar shows between them, contents untouched
        let spans = capsule_spans(&[(100, 244), (248, 400), (400, 520), (524, 596)], 6, 10, 28, 4, 1000);
        for pair in spans.windows(2) {
            assert!(pair[1].0 - pair[0].1 >= 10, "{spans:?}");
        }
        assert_eq!(spans.len(), 4);
        // squeezed to fit: capsules still never overlap, swap order, or vanish
        let tight = capsule_spans(&[(0, 44), (48, 92), (92, 122), (122, 200), (204, 236), (240, 312)], 6, 10, 28, 4, 316);
        assert_eq!(tight.len(), 6);
        for pair in tight.windows(2) {
            assert!(pair[1].0 > pair[0].1, "{tight:?}");
        }
        // the bar's own edges bound the first and last capsule
        assert_eq!(capsule_spans(&[(2, 40), (960, 998)], 6, 10, 28, 4, 996), vec![(4, 46), (954, 996)]);
    }

    #[test]
    fn clusters_and_rows_split_where_the_bar_detaches() {
        // gear detached from the centred lead/Start cluster; adjacent keys merge; empty drops
        assert_eq!(cluster_spans(&[(22, 58), (600, 644), (648, 692), (696, 740), (0, 0)], 18), vec![(22, 58), (600, 740)]);
        assert_eq!(cluster_spans(&[(22, 66), (70, 106), (112, 156)], 18), vec![(22, 156)]); // align-left: one cluster
        assert_eq!(cluster_spans(&[], 18), Vec::<(i32, i32)>::new());
        // secondary row: Start apart from the apps, each hidden in turn, and an empty bar
        let slots = [(100, 36), (138, 36), (176, 36)];
        assert_eq!(row_groups(&[0, 3, 5], &slots), vec![(100, 136), (138, 212)]);
        assert_eq!(row_groups(&[3, 5], &slots[..2]), vec![(100, 174)]);
        assert_eq!(row_groups(&[0], &slots[..1]), vec![(100, 136)]);
        assert_eq!(row_groups(&[], &[]), Vec::<(i32, i32)>::new());
    }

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
