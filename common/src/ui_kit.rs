//! Native UI interaction logic, learned from eight web UI projects and reimplemented for WinRust's
//! own GDI painters (ideas only, no code copied): Magic UI (border beam, shimmer, marquee, number
//! ticker), Radix Primitives (roving focus, focus trap, dismissable layers, typeahead), Motion
//! (spring physics, FLIP layout interpolation, interruptible values), react-dropzone (accept /
//! size / count validation with explicit rejections), ECharts (nice axis ticks, LTTB sampling,
//! smooth series), anime.js (stagger, keyframe timelines, easings), cmdk (fuzzy command scoring
//! and ranking) and animated theme switches (circular reveal from the click point).
//! Everything here is pure and allocation-light: painters call it per frame, so no clock, disk or
//! window access, and every function clamps hostile input instead of panicking.

pub fn clamp01(t: f32) -> f32 { if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 } }
pub fn lerp(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * clamp01(t) }
pub fn ease_out_cubic(t: f32) -> f32 { let t = clamp01(t); 1.0 - (1.0 - t).powi(3) }
pub fn ease_in_cubic(t: f32) -> f32 { let t = clamp01(t); t * t * t }
pub fn ease_in_out(t: f32) -> f32 { let t = clamp01(t); t * t * (3.0 - 2.0 * t) }
pub fn ease_out_expo(t: f32) -> f32 { let t = clamp01(t); if t >= 1.0 { 1.0 } else { 1.0 - 2f32.powf(-10.0 * t) } }
/// Overshoots past 1 then settles (panel / island spring feel); `s` tunes the overshoot.
pub fn ease_out_back(t: f32, s: f32) -> f32 {
    let t = clamp01(t) - 1.0;
    1.0 + t * t * ((s + 1.0) * t + s)
}
/// CSS cubic-bezier(x1,y1,x2,y2) evaluated at x, solved by bisection (monotonic, frame-cheap).
pub fn cubic_bezier(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let x = clamp01(x);
    let curve = |u: f32, a: f32, b: f32| {
        let v = 1.0 - u;
        3.0 * v * v * u * a + 3.0 * v * u * u * b + u * u * u
    };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if curve(mid, x1, x2) < x { lo = mid } else { hi = mid }
    }
    curve((lo + hi) / 2.0, y1, y2)
}

/// Motion-style spring: interruptible (retarget keeps velocity), semi-implicit Euler with the
/// step capped so a long frame or a hitch can never explode it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring { pub x: f32, pub v: f32, pub stiffness: f32, pub damping: f32, pub mass: f32 }
impl Spring {
    pub fn new(x: f32) -> Self { let (stiffness, damping) = crate::ui_anim::SPRING_SOFT; Self { x, v: 0.0, stiffness, damping, mass: 1.0 } }
    /// The island's near-critical preset: quicker, a hint of overshoot, no bounce.
    pub fn island(x: f32) -> Self { let (stiffness, damping) = crate::ui_anim::SPRING_ISLAND; Self { x, v: 0.0, stiffness, damping, mass: 1.0 } }
    pub fn step(&mut self, target: f32, dt_ms: f32) -> f32 {
        let mut dt = (dt_ms / 1000.0).clamp(0.0, 0.05);
        while dt > 0.0 {
            let h = dt.min(1.0 / 240.0);
            let f = -self.stiffness * (self.x - target) - self.damping * self.v;
            self.v += f / self.mass.max(0.01) * h;
            self.x += self.v * h;
            dt -= h;
        }
        if self.settled(target) { self.x = target; self.v = 0.0; }
        self.x
    }
    pub fn settled(&self, target: f32) -> bool { (self.x - target).abs() < 0.001 && self.v.abs() < 0.01 }
}

/// FLIP layout interpolation between two rects (x, y, w, h), eased.
pub fn flip_rect(from: (f32, f32, f32, f32), to: (f32, f32, f32, f32), t: f32) -> (f32, f32, f32, f32) {
    let e = ease_out_cubic(t);
    (lerp(from.0, to.0, e), lerp(from.1, to.1, e), lerp(from.2, to.2, e), lerp(from.3, to.3, e))
}

/// anime.js stagger: delay for item `i` of `total`; from the centre when asked (grid/list reveal).
pub fn stagger_delay(i: usize, total: usize, step_ms: f32, from_center: bool) -> f32 {
    if total == 0 { return 0.0; }
    let d = if from_center {
        (i as f32 - (total - 1) as f32 / 2.0).abs()
    } else {
        i.min(total - 1) as f32
    };
    d * step_ms.max(0.0)
}
/// Keyframe timeline sample: keys are (time 0..1, value), each segment ease-in-out.
pub fn keyframe_sample(keys: &[(f32, f32)], t: f32) -> f32 {
    let Some(&(t0, v0)) = keys.first() else { return 0.0 };
    let t = clamp01(t);
    if t <= t0 { return v0; }
    for w in keys.windows(2) {
        let ((a, va), (b, vb)) = (w[0], w[1]);
        if t <= b {
            return if b > a { lerp(va, vb, ease_in_out((t - a) / (b - a))) } else { vb };
        }
    }
    keys.last().map_or(v0, |k| k.1)
}

/// Magic UI marquee: offset of a duplicated strip; the seam hides because content repeats every
/// `period` px. Paused (hover) freezes it; reverse runs it the other way.
pub fn marquee_offset(elapsed_ms: f32, period_px: f32, speed_px_s: f32, reverse: bool, paused: bool) -> f32 {
    if paused || period_px <= 0.0 { return 0.0; }
    let d = (elapsed_ms.max(0.0) / 1000.0 * speed_px_s.max(0.0)).rem_euclid(period_px);
    if reverse { d - period_px } else { -d }
}
/// Border-beam position: fraction `t` around a w x h rect's perimeter -> (x, y) on the border.
pub fn border_beam_pos(t: f32, w: f32, h: f32) -> (f32, f32) {
    let (w, h) = (w.max(0.0), h.max(0.0));
    let per = 2.0 * (w + h);
    if per <= 0.0 { return (0.0, 0.0); }
    let mut d = clamp01(t) * per;
    if d <= w { return (d, 0.0); }
    d -= w;
    if d <= h { return (w, d); }
    d -= h;
    if d <= w { return (w - d, h); }
    (0.0, h - (d - w))
}
/// Shimmer sweep centre (0..1 across the surface) with a rest gap between sweeps.
pub fn shimmer_phase(elapsed_ms: f32, sweep_ms: f32, rest_ms: f32) -> Option<f32> {
    let cycle = sweep_ms.max(1.0) + rest_ms.max(0.0);
    let at = elapsed_ms.max(0.0).rem_euclid(cycle);
    (at < sweep_ms).then(|| ease_in_out(at / sweep_ms.max(1.0)))
}
/// Number ticker: spring-eased count between two values (decimals kept, caller formats).
pub fn number_ticker(from: f32, to: f32, t: f32) -> f32 { lerp(from, to, ease_out_expo(t)) }

/// Radix roving focus / focus trap: next enabled index moving `delta`, wrapping; None if all off.
pub fn roving_next(cur: usize, len: usize, delta: i32, disabled: &[bool]) -> Option<usize> {
    if len == 0 { return None; }
    let off = |i: usize| disabled.get(i).copied().unwrap_or(false);
    if (0..len).all(off) { return None; }
    let step = if delta < 0 { -1isize } else { 1 };
    let mut i = cur.min(len - 1) as isize;
    for _ in 0..len {
        i = (i + step).rem_euclid(len as isize);
        if !off(i as usize) { return Some(i as usize); }
    }
    None
}
/// Dismissable layers: Escape / outside press closes only the top layer; returns its index.
pub fn dismiss_top(open_layers: usize) -> Option<usize> { open_layers.checked_sub(1) }
/// Menu typeahead: first label starting with the typed prefix, searching after `cur` and wrapping.
pub fn typeahead(labels: &[&str], prefix: &str, cur: usize) -> Option<usize> {
    if labels.is_empty() || prefix.is_empty() { return None; }
    let p = prefix.to_lowercase();
    (0..labels.len()).map(|k| (cur + 1 + k) % labels.len())
        .find(|&i| labels[i].to_lowercase().starts_with(&p))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropReject { InvalidType, TooLarge, TooSmall, TooMany }
#[derive(Clone, Debug, Default)]
pub struct DropRules { pub exts: Vec<String>, pub max_size: u64, pub min_size: u64, pub max_files: usize }
/// react-dropzone validation: every file is accepted or rejected with a reason, never dropped
/// silently. `exts` empty accepts all; sizes 0 mean no limit; max_files 0 means no limit.
pub fn validate_drop(files: &[(String, u64)], rules: &DropRules) -> (Vec<usize>, Vec<(usize, DropReject)>) {
    let (mut ok, mut bad) = (Vec::new(), Vec::new());
    for (i, (name, size)) in files.iter().enumerate() {
        let ext = name.rsplit('.').next().filter(|e| e.len() < name.len()).unwrap_or("");
        let reason = if !rules.exts.is_empty()
            && !rules.exts.iter().any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(ext)) {
            Some(DropReject::InvalidType)
        } else if rules.max_size > 0 && *size > rules.max_size {
            Some(DropReject::TooLarge)
        } else if *size < rules.min_size {
            Some(DropReject::TooSmall)
        } else if rules.max_files > 0 && ok.len() >= rules.max_files {
            Some(DropReject::TooMany)
        } else { None };
        match reason { Some(r) => bad.push((i, r)), None => ok.push(i) }
    }
    (ok, bad)
}

/// ECharts nice axis ticks: 1/2/5 x 10^n steps covering [min, max] with about `count` ticks.
pub fn nice_ticks(min: f64, max: f64, count: usize) -> Vec<f64> {
    if !min.is_finite() || !max.is_finite() || count == 0 { return Vec::new(); }
    let (lo, hi) = if max > min { (min, max) } else { (min, min + 1.0) };
    let raw = (hi - lo) / count as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * mag)
        .find(|s| *s >= raw).unwrap_or(10.0 * mag);
    let start = (lo / step).floor() * step;
    let mut out = Vec::new();
    let mut v = start;
    while v <= hi + step * 0.5 && out.len() < count + 3 {
        out.push((v * 1e10).round() / 1e10);
        v += step;
    }
    out
}
/// LTTB downsampling (ECharts `sampling: 'lttb'`): keeps peaks and shape in `max` points.
pub fn lttb(points: &[(f64, f64)], max: usize) -> Vec<(f64, f64)> {
    if max < 3 || points.len() <= max { return points.to_vec(); }
    let mut out = vec![points[0]];
    let bucket = (points.len() - 2) as f64 / (max - 2) as f64;
    let mut a = 0usize;
    for i in 0..max - 2 {
        let (s, e) = (((i as f64 * bucket) as usize + 1), (((i + 1) as f64 * bucket) as usize + 1).min(points.len() - 1));
        let (ns, ne) = (e, (((i + 2) as f64 * bucket) as usize + 1).min(points.len()));
        let (mut ax, mut ay, mut n) = (0.0, 0.0, 0usize);
        for p in &points[ns..ne.max(ns + 1).min(points.len())] { ax += p.0; ay += p.1; n += 1; }
        let (ax, ay) = (ax / n.max(1) as f64, ay / n.max(1) as f64);
        let (px, py) = points[a];
        let mut best = s;
        let mut best_area = -1.0f64;
        for j in s..e.max(s + 1) {
            let (x, y) = points[j];
            let area = ((px - ax) * (y - py) - (px - x) * (ay - py)).abs();
            if area > best_area { best_area = area; best = j; }
        }
        out.push(points[best]);
        a = best;
    }
    out.push(*points.last().unwrap());
    out
}
/// Catmull-Rom smooth series through the points (ECharts `smooth: true`), `per` samples a span.
pub fn smooth_series(points: &[(f32, f32)], per: usize) -> Vec<(f32, f32)> {
    if points.len() < 3 || per == 0 { return points.to_vec(); }
    let mut out = Vec::with_capacity(points.len() * per);
    for i in 0..points.len() - 1 {
        let p0 = points[i.saturating_sub(1)];
        let (p1, p2) = (points[i], points[i + 1]);
        let p3 = points[(i + 2).min(points.len() - 1)];
        for k in 0..per {
            let t = k as f32 / per as f32;
            let cr = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                    + (3.0 * b - a - 3.0 * c + d) * t * t * t)
            };
            out.push((cr(p0.0, p1.0, p2.0, p3.0), cr(p0.1, p1.1, p2.1, p3.1)));
        }
    }
    out.push(*points.last().unwrap());
    out
}

/// cmdk fuzzy score: subsequence match, bonuses for word starts / consecutive / exact prefix,
/// penalty for gaps and length. None when the query is not a subsequence (case-insensitive).
pub fn fuzzy_score(query: &str, target: &str) -> Option<i32> {
    let q: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if q.is_empty() { return Some(0); }
    let t: Vec<char> = target.chars().flat_map(char::to_lowercase).collect();
    let (mut score, mut ti, mut prev_hit) = (0i32, 0usize, false);
    for &qc in &q {
        let mut found = None;
        while ti < t.len() {
            if t[ti] == qc { found = Some(ti); ti += 1; break; }
            ti += 1;
            score -= 1;
        }
        let at = found?;
        score += 10;
        if prev_hit { score += 15; }
        if at == 0 || matches!(t[at - 1], ' ' | '-' | '_' | '\\' | '/' | '.') { score += 20; }
        prev_hit = true;
    }
    if t.starts_with(&q) { score += 50; }
    Some(score - (t.len() as i32) / 4)
}
/// Rank command labels for a query: best first, non-matches dropped, stable for ties.
pub fn rank_commands(query: &str, labels: &[&str]) -> Vec<(usize, i32)> {
    let mut scored: Vec<(usize, i32)> = labels.iter().enumerate()
        .filter_map(|(i, l)| fuzzy_score(query, l).map(|s| (i, s))).collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    scored
}

/// Animated theme switch: radius a circular reveal from (cx, cy) needs to cover a w x h surface.
pub fn reveal_radius(cx: f32, cy: f32, w: f32, h: f32) -> f32 {
    let dx = cx.max(w - cx);
    let dy = cy.max(h - cy);
    (dx * dx + dy * dy).sqrt()
}
pub fn blend_rgb(a: u32, b: u32, t: f32) -> u32 {
    let e = clamp01(t);
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        (x + (y - x) * e).round() as u32
    };
    ch(0) | ch(8) << 8 | ch(16) << 16
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn easings_and_bezier_endpoints() {
        for f in [ease_out_cubic, ease_in_cubic, ease_in_out, ease_out_expo] {
            assert_eq!(f(0.0), 0.0);
            assert!((f(1.0) - 1.0).abs() < 1e-6);
            assert_eq!(f(f32::NAN), 0.0);
        }
        assert!(ease_out_back(0.7, 1.7) > 1.0);
        assert!((cubic_bezier(0.5, 0.42, 0.0, 0.58, 1.0) - 0.5).abs() < 0.01);
    }
    #[test]
    fn spring_settles_and_retargets() {
        let mut s = Spring::new(0.0);
        for _ in 0..240 { s.step(1.0, 16.0); }
        assert_eq!(s.x, 1.0);
        let mut s = Spring::new(0.0);
        s.step(10.0, 16.0);
        let v = s.v;
        s.step(0.0, 16.0);
        assert!(v > 0.0 && s.x > 0.0, "velocity carries through a retarget");
        let mut s = Spring::new(0.0);
        assert!(s.step(1.0, 60_000.0).is_finite(), "a huge frame cannot explode it");
    }
    #[test]
    fn stagger_keyframes_marquee_beam() {
        assert_eq!(stagger_delay(2, 5, 80.0, false), 160.0);
        assert_eq!(stagger_delay(2, 5, 80.0, true), 0.0);
        assert_eq!(keyframe_sample(&[(0.0, 0.0), (0.5, 10.0), (1.0, 0.0)], 0.5), 10.0);
        assert_eq!(marquee_offset(1000.0, 200.0, 100.0, false, false), -100.0);
        assert_eq!(marquee_offset(1000.0, 200.0, 100.0, false, true), 0.0);
        assert_eq!(border_beam_pos(0.0, 100.0, 50.0), (0.0, 0.0));
        assert_eq!(border_beam_pos(0.5, 100.0, 50.0), (100.0, 50.0));
        assert!(shimmer_phase(100.0, 600.0, 2000.0).is_some());
        assert!(shimmer_phase(1000.0, 600.0, 2000.0).is_none());
        assert_eq!(number_ticker(0.0, 100.0, 1.0), 100.0);
    }
    #[test]
    fn radix_focus_and_typeahead() {
        let off = [false, true, false];
        assert_eq!(roving_next(0, 3, 1, &off), Some(2));
        assert_eq!(roving_next(2, 3, 1, &off), Some(0), "wraps");
        assert_eq!(roving_next(0, 3, -1, &off), Some(2));
        assert_eq!(roving_next(0, 2, 1, &[true, true]), None);
        assert_eq!(dismiss_top(3), Some(2));
        assert_eq!(dismiss_top(0), None);
        assert_eq!(typeahead(&["Apple", "Banana", "Apricot"], "ap", 0), Some(2));
    }
    #[test]
    fn dropzone_validation_reasons() {
        let rules = DropRules { exts: vec!["png".into(), ".jpg".into()], max_size: 100, min_size: 1, max_files: 1 };
        let files = vec![("a.png".into(), 50), ("b.gif".into(), 50), ("c.jpg".into(), 500), ("d.png".into(), 50)];
        let (ok, bad) = validate_drop(&files, &rules);
        assert_eq!(ok, vec![0]);
        assert_eq!(bad, vec![(1, DropReject::InvalidType), (2, DropReject::TooLarge), (3, DropReject::TooMany)]);
    }
    #[test]
    fn echarts_ticks_lttb_smooth() {
        assert_eq!(nice_ticks(0.0, 97.0, 5), vec![0.0, 20.0, 40.0, 60.0, 80.0, 100.0]);
        let pts: Vec<(f64, f64)> = (0..1000).map(|i| (i as f64, if i == 500 { 100.0 } else { 0.0 })).collect();
        let down = lttb(&pts, 50);
        assert_eq!(down.len(), 50);
        assert!(down.iter().any(|p| p.1 == 100.0), "the peak survives sampling");
        let smooth = smooth_series(&[(0.0, 0.0), (1.0, 10.0), (2.0, 0.0)], 4);
        assert_eq!(smooth.len(), 9);
        assert_eq!(smooth[0], (0.0, 0.0));
    }
    #[test]
    fn cmdk_fuzzy_ranking() {
        assert!(fuzzy_score("vscode", "Visual Studio Code").is_some());
        assert_eq!(fuzzy_score("xyz", "Visual Studio Code"), None);
        let ranked = rank_commands("set", &["Reset", "Settings", "Open file"]);
        assert_eq!(ranked[0].0, 1, "prefix beats substring");
        assert_eq!(ranked.len(), 2);
    }
    #[test]
    fn theme_reveal_and_blend() {
        assert!((reveal_radius(0.0, 0.0, 300.0, 400.0) - 500.0).abs() < 0.01);
        assert_eq!(blend_rgb(0x000000, 0xffffff, 0.5), 0x808080);
        assert_eq!(flip_rect((0.0, 0.0, 10.0, 10.0), (100.0, 0.0, 20.0, 10.0), 1.0), (100.0, 0.0, 20.0, 10.0));
    }
}
