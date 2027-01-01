//! One Smooth capsule surface, shared by the bars and the panels: the span arithmetic that
//! keeps neighbouring capsules apart, the deep-black/glass fill and the flowing rim.
//! (split out of smooth.rs; shares its items through `super::*`).

use super::*;
use windows_sys::Win32::Graphics::GdiPlus::{GdipCreatePen1, GdipDeleteGraphics, GdipDeletePen, GdipDrawLine, GdipSetPenColor, GdipSetPenEndCap, GdipSetPenStartCap, GdipSetPenWidth, LineCapRound, UnitPixel};

/// Capsule spans for ordered content spans: each grows by `pad`, then neighbours closer than
/// `min_gap` give back padding and shrink into their own air (never below `min_w`) until the gap
/// is clear, so crowded bars keep separate capsules and none covers the next group's content.
pub(crate) fn capsule_spans(content: &[(i32, i32)], pad: i32, min_gap: i32, min_w: i32, lo: i32, hi: i32) -> Vec<(i32, i32)> {
    let mut spans: Vec<(i32, i32)> = content.iter().filter(|&&(a, b)| b > a).map(|&(a, b)| ((a - pad).max(lo), (b + pad).min(hi))).collect();
    let kept: Vec<(i32, i32)> = content.iter().copied().filter(|&(a, b)| b > a).collect();
    for i in 1..spans.len() {
        let need = min_gap - (spans[i].0 - spans[i - 1].1);
        if need <= 0 {
            continue;
        }
        // split the shortfall, each side keeping `min_w` of itself
        let left_room = (spans[i - 1].1 - (kept[i - 1].0 + min_w.min(kept[i - 1].1 - kept[i - 1].0))).max(0);
        let right_room = ((kept[i].1 - min_w.min(kept[i].1 - kept[i].0)) - spans[i].0).max(0);
        let give = (need / 2).min(left_room);
        spans[i - 1].1 -= give;
        spans[i].0 += (need - give).min(right_room);
        if spans[i].0 - spans[i - 1].1 < min_gap {
            // truly crowded: split at the contents' midpoint, never overlapping or swapping
            let mid = (kept[i - 1].1 + kept[i].0) / 2;
            spans[i - 1].1 = spans[i - 1].1.min(mid - min_gap / 2).max(kept[i - 1].0 + 1);
            spans[i].0 = spans[i].0.max(spans[i - 1].1 + 1).min(kept[i].1 - 1);
        }
    }
    spans.retain(|&(a, b)| b - a >= 8);
    spans
}

/// Merge spans within `max_gap` into one cluster each; a detached span stays its own cluster
/// instead of stretching one capsule over the empty bar. Pure.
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

/// A secondary bar's row as capsule content: Start its own span, the apps one span. Pure.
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

/// One capsule: deep black + flowing rim in Colour glow, dark glass + faint rim in Smooth.
pub(crate) unsafe fn capsule(dc: HDC, r: RECT, rad: i32) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w < 8 || h < 8 {
        return;
    }
    let rad = rad.min(w / 2).min(h / 2).max(2);
    // solid (transparency off / contrast theme): fully opaque, and flow_rim stays still
    let solid = winrust_common::motion::glass_solid();
    if glow_style() {
        mac::fill_round(dc, r.left as f32, r.top as f32, w as f32, h as f32, rad as f32, rgb(8, 8, 10), if solid { 1.0 } else { 0.92 });
        volume(dc, r, rad);
        flow_rim(dc, r, rad as f32, true);
    } else {
        mac::fill_round(dc, r.left as f32, r.top as f32, w as f32, h as f32, rad as f32, pal().bg, if solid { 1.0 } else { 0.82 });
        mac::wash(dc, r, 0.10, rad);
        volume(dc, r, rad);
        flow_rim(dc, r, rad as f32, false);
    }
}

/// The glass volume over the base fill (which never changes colour): a bright membrane under the
/// top edge fading into a darkened foot, an inner dark seam, and bounce light along the bottom.
/// Low-alpha films inset from the corners, so nothing spills past the capsule's own outline.
unsafe fn volume(dc: HDC, r: RECT, rad: i32) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let inset = (rad / 2).max(sc(2)) as f32;
    let band = (h / 3).clamp(sc(3), sc(28)) as f32;
    let (x, bw) = (r.left as f32 + inset, w as f32 - 2.0 * inset);
    if bw < 8.0 { return; }
    mac::fill_round(dc, x, r.top as f32 + sc(2) as f32, bw, band, band / 2.0, rgb(255, 255, 255), 0.055);
    mac::fill_round(dc, x, r.bottom as f32 - sc(2) as f32 - band, bw, band, band / 2.0, rgb(0, 0, 0), 0.10);
    mac::fill_round(dc, x, r.top as f32 + sc(3) as f32, bw, sc(1).max(1) as f32, 0.5, rgb(0, 0, 0), 0.16);
    mac::fill_round(dc, x, r.bottom as f32 - sc(4) as f32, bw, sc(1).max(1) as f32, 0.5, rgb(255, 255, 255), 0.08);
}

/// A flyout/menu panel's capsule ground (`panel_rim` draws the rim after the backdrop tint).
pub(crate) unsafe fn panel_capsule(dc: HDC, r: RECT, rad: i32) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w < 8 || h < 8 {
        return;
    }
    let rad = rad.min(w / 2).min(h / 2).max(2);
    let solid = winrust_common::motion::glass_solid();
    if glow_style() {
        mac::fill_round(dc, r.left as f32, r.top as f32, w as f32, h as f32, rad as f32, rgb(8, 8, 10), if solid { 1.0 } else { 0.97 });
    } else {
        mac::fill_round(dc, r.left as f32, r.top as f32, w as f32, h as f32, rad as f32, pal().bg, if solid { 1.0 } else { 0.94 });
        mac::wash(dc, r, 0.06, rad);
    }
    volume(dc, r, rad);
}

pub(crate) unsafe fn panel_rim(dc: HDC, r: RECT, rad: i32) {
    let rad = rad.min((r.right - r.left) / 2).min((r.bottom - r.top) / 2).max(2);
    flow_rim(dc, r, rad as f32, glow_style());
}

/// A popup's whole capsule surface in one call (tooltips, notices, window previews).
pub(crate) unsafe fn panel_surface(dc: HDC, r: RECT, rad: i32) {
    panel_capsule(dc, r, rad);
    panel_rim(dc, r, rad);
}

/// The capsule's rim: faint iridescent line plus a travelling head in Colour glow, faint still
/// silver in Smooth. Only the rim; the fill under it is already painted.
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
    // solid glass, animations off, Smooth or a fullscreen app: the still line only (phase -1)
    let phase = if glow && winrust_common::motion::enabled() && !winrust_common::motion::glass_solid() && !FULLSCREEN.load(Relaxed) {
        winrust_common::style::flow_phase() // shared phase: every glowing surface stays in step
    } else { -1.0 };
    // segments by perimeter, capped: seven capsules at a flat 80 each cost too many pens
    let n = (((2.0 * (w + h)) / 20.0) as usize).clamp(40, 88);
    let pts: Vec<(f32, f32)> = (0..=n).map(|i| rim_point(x, y, w, h, rad, i as f32 / n as f32)).collect();
    // One pen (and one halo pen) recoloured per segment: per-segment pens hitched the repaint.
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
        // rim alpha/width/refraction from one rule; the head bends toward the centre
        let topness = 1.0 - ((pts[i].1 - y) / h).clamp(0.0, 1.0);
        let (a, width, refract) = winrust_common::ui_anim::glass_edge(behind, topness);
        let (a, width) = if glow { (a, width) } else { (a * 0.55, width.min(1.2)) };
        let toward = |p: (f32, f32), d: f32| {
            let (dx, dy) = (x + w / 2.0 - p.0, y + h / 2.0 - p.1);
            let len = (dx * dx + dy * dy).sqrt().max(0.001);
            (p.0 + dx / len * d, p.1 + dy / len * d)
        };
        let (p0, p1) = (toward(pts[i], refract * 0.4), toward(pts[i + 1], refract * 0.4));
        if glow && behind < 0.20 && !halo.is_null() {
            // pastel halo under the travelling head, wider and softer than the rim itself
            let (pr, pg, pb) = winrust_common::ui_anim::pastel_glass(t - phase.max(0.0));
            GdipSetPenColor(halo, mac_argb(rgb(pr, pg, pb), a * 0.32));
            GdipSetPenWidth(halo, width + 3.0);
            GdipDrawLine(g, halo, p0.0, p0.1, p1.0, p1.1);
            // dispersion: the head's fringe, hue-shifted and 1 px inside the rim, fading with it
            let (dr, dg, db) = winrust_common::ui_anim::pastel_glass(t - phase.max(0.0) + 0.10);
            let (q0, q1) = (toward(p0, 1.0), toward(p1, 1.0));
            GdipSetPenColor(halo, mac_argb(rgb(dr, dg, db), a * 0.38 * (1.0 - behind / 0.20)));
            GdipSetPenWidth(halo, 1.0);
            GdipDrawLine(g, halo, q0.0, q0.1, q1.0, q1.1);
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

/// The point at fraction `t` of a rounded rectangle's rim, by arc length (even travel speed).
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

/// The rim's iridescent colour at fraction `t`; the caller offsets it by the flow phase.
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
