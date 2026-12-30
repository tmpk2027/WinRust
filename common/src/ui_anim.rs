//! Micro-interaction curves and motion rules, learned from nine web UI libraries and reimplemented
//! natively for WinRust's GDI painters (ideas only, no code copied): affectUI (restrained component
//! taste: small, quick, never bouncy by default), NumberFlow (per-digit rolling with the sign kept
//! in its own aligned column), Magic UI (press / hover micro-interactions), Liquid Glass (a bright
//! refracting rim that is strongest where light hits), dnd kit (the drop slot is decided at slot
//! midpoints and neighbours glide into the vacated space), Bezier Easing (two control points,
//! solved exactly), Motion (frame-rate independent glides that can retarget mid-flight), React Bits
//! (per-character / per-row stagger, dynamic rim light) and Animate UI (elastic switch knobs and a
//! smooth loading sweep). Pure and allocation-light except `digit_roll`: painters call these per
//! frame, so no clock, disk or window access, and hostile input is clamped instead of panicking.

pub fn clamp01(t: f32) -> f32 { if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 } }

/// The one duration scale for the whole shell (affectUI restraint: small and quick, closing
/// faster than opening, nothing bouncy by default). Every surface reads these instead of
/// copying numbers, so hover, panels, presses and digits move with one hand everywhere.
/// MICRO: selection glides and press-in. HOVER: hover / row feedback. CLOSE: leaving.
/// PANEL: a view or list settling in. OPEN: a panel growing out of the bar.
/// PRESS: the click flash decaying. DIGIT: one NumberFlow roll.
pub const DUR_MICRO_MS: f32 = 90.0;
pub const DUR_HOVER_MS: f32 = 140.0;
pub const DUR_CLOSE_MS: f32 = 170.0;
pub const DUR_PANEL_MS: f32 = 220.0;
pub const DUR_OPEN_MS: f32 = 240.0;
pub const DUR_PRESS_MS: f32 = 320.0;
/// A popup springing out of its anchor (the Apple feel: response about a third of a second,
/// damping just under critical, so it settles with one small overshoot and no bounce).
pub const DUR_POP_MS: f32 = 340.0;
pub const DUR_DIGIT_MS: f32 = 360.0;
/// Row stagger step (React Bits) and the tighter per-digit step (NumberFlow, from the right).
pub const STAGGER_STEP_MS: f32 = 40.0;
pub const DIGIT_STAGGER_MS: f32 = 45.0;
/// The two spring presets (Motion: stiffness / damping, mass 1): SOFT for values gliding to a
/// target, ISLAND for the island's near-critical resize (a hint of overshoot, no bounce).
pub const SPRING_SOFT: (f32, f32) = (320.0, 30.0);
pub const SPRING_ISLAND: (f32, f32) = (700.0, 50.0);
/// Exponential-approach speed (per second) that covers about 95% of the distance in `dur_ms`,
/// so frame-rate independent glides share the duration scale above instead of magic speeds.
pub fn approach_speed(dur_ms: f32) -> f32 { 3000.0 / dur_ms.max(1.0) }

/// A CSS cubic-bezier(x1, y1, x2, y2) curve: the two control points are the whole tuning knob.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bezier { pub x1: f32, pub y1: f32, pub x2: f32, pub y2: f32 }

impl Bezier {
    /// Arriving things decelerate hard and settle without overshoot (panels, settings rows).
    pub const SNAP: Self = Self { x1: 0.22, y1: 1.0, x2: 0.36, y2: 1.0 };
    /// Symmetric ease-in-out for hovers and glides that may reverse mid-flight.
    pub const GLIDE: Self = Self { x1: 0.42, y1: 0.0, x2: 0.58, y2: 1.0 };
    /// A touch of overshoot for knobs and presses (Animate UI's elastic feel, kept small).
    pub const PRESS: Self = Self { x1: 0.34, y1: 1.35, x2: 0.64, y2: 1.0 };
    /// The popup spring: fast out of the anchor, one gentle overshoot past the resting place,
    /// then settle. For positions and scale, never opacity (alpha clamps at opaque).
    pub const POP: Self = Self { x1: 0.30, y1: 1.24, x2: 0.46, y2: 1.0 };

    fn axis(u: f32, a: f32, b: f32) -> f32 {
        let v = 1.0 - u;
        3.0 * v * v * u * a + 3.0 * v * u * u * b + u * u * u
    }
    fn slope(u: f32, a: f32, b: f32) -> f32 {
        let v = 1.0 - u;
        3.0 * v * v * a + 6.0 * v * u * (b - a) + 3.0 * u * u * (1.0 - b)
    }
    /// y at x: Newton steps from u = x, falling back to bisection whenever Newton would leave
    /// [0, 1] or the slope is too flat to trust (flat control points are the hostile case).
    pub fn eval(self, x: f32) -> f32 {
        let x = clamp01(x);
        if x == 0.0 || x == 1.0 { return x; }
        let (mut lo, mut hi, mut u) = (0.0f32, 1.0f32, x);
        for _ in 0..8 {
            let err = Self::axis(u, self.x1, self.x2) - x;
            if err.abs() < 1e-6 { break; }
            if err > 0.0 { hi = u } else { lo = u }
            let d = Self::slope(u, self.x1, self.x2);
            let next = if d.abs() > 1e-6 { u - err / d } else { f32::NAN };
            u = if next.is_finite() && next > lo && next < hi { next } else { (lo + hi) / 2.0 };
        }
        Self::axis(u, self.y1, self.y2)
    }
}

/// Popup progress `elapsed_ms` into the spring: 0 at the anchor, a touch past 1 near the end,
/// exactly 1 when settled. Every popup (flyout panel, context menu, drop-down) reads this one
/// curve, so they all spring with the same hand.
pub fn pop_t(elapsed_ms: f32) -> f32 { Bezier::POP.eval(elapsed_ms / DUR_POP_MS) }

/// One popup frame: (opacity, scale, rise) — fade on the plain snap curve, grow from 96% with
/// the spring's overshoot, and rise the last stretch into place (rise is the part still to go,
/// in units of the caller's travel; negative for the overshoot past home).
pub fn popup_frame(elapsed_ms: f32) -> (f32, f32, f32) {
    let t = pop_t(elapsed_ms);
    (Bezier::SNAP.eval(elapsed_ms / DUR_POP_MS), 0.96 + 0.04 * t, 1.0 - t)
}

/// Magic UI press flash: 1 at the click, gone quickly and smoothly (t is elapsed / duration).
pub fn press_flash(t: f32) -> f32 { 1.0 - Bezier::SNAP.eval(t) }

/// React Bits stagger: item `i` starts `step_ms` after the previous one and eases over `dur_ms`;
/// returns its eased 0..1 progress at `elapsed_ms`. Used per row and per digit alike.
pub fn stagger_t(i: usize, elapsed_ms: f32, step_ms: f32, dur_ms: f32) -> f32 {
    let local = (elapsed_ms - i as f32 * step_ms.max(0.0)) / dur_ms.max(1.0);
    Bezier::GLIDE.eval(local)
}

/// One NumberFlow column: the incoming glyph and the outgoing one, each with a vertical offset
/// in line heights (positive = below its place) and an opacity, so a painter draws both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DigitSlot {
    pub ch: char,
    pub dy: f32,
    pub alpha: f32,
    pub prev_ch: char,
    pub prev_dy: f32,
    pub prev_alpha: f32,
}

/// NumberFlow digit rolling from `from` to `to` at progress `t`: columns stay right-aligned, the
/// sign keeps its own column (so -9 -> 10 does not shift the digits), changed digits roll in the
/// direction of the change with a small per-digit stagger from the right, unchanged digits sit
/// still, and a leading digit that appears or vanishes fades in its own column.
pub fn digit_roll(from: i64, to: i64, t: f32) -> Vec<DigitSlot> {
    let t = clamp01(t);
    let digits = |v: i64| v.unsigned_abs().to_string();
    let (a, b) = (digits(from), digits(to));
    let width = a.len().max(b.len());
    let pad = |s: &str| format!("{:>width$}", s);
    let (a, b) = (pad(&a), pad(&b));
    let dir = if to >= from { 1.0 } else { -1.0 };
    let mut out = Vec::with_capacity(width + 1);
    if from < 0 || to < 0 {
        let e = Bezier::GLIDE.eval(t);
        let (ch, alpha) = if to < 0 { ('-', e.max(if from < 0 { 1.0 } else { 0.0 })) } else { (' ', 1.0) };
        let prev_alpha = if from < 0 && to >= 0 { 1.0 - e } else { 0.0 };
        out.push(DigitSlot { ch, dy: 0.0, alpha, prev_ch: '-', prev_dy: 0.0, prev_alpha });
    }
    for (i, (ca, cb)) in a.chars().zip(b.chars()).enumerate() {
        if ca == cb {
            out.push(DigitSlot { ch: cb, dy: 0.0, alpha: 1.0, prev_ch: ca, prev_dy: 0.0, prev_alpha: 0.0 });
            continue;
        }
        // the units column leads, higher columns follow a beat later (React Bits stagger); the
        // step shrinks for wide numbers so every column still lands inside the one roll
        let step = if width > 1 { DIGIT_STAGGER_MS.min(DUR_DIGIT_MS / 2.0 / (width - 1) as f32) } else { 0.0 };
        let e = stagger_t(width - 1 - i, t * DUR_DIGIT_MS, step, DUR_DIGIT_MS - step * (width - 1) as f32);
        out.push(DigitSlot {
            ch: cb,
            dy: (1.0 - e) * 0.55 * dir,
            alpha: e,
            prev_ch: ca,
            prev_dy: -e * 0.55 * dir,
            prev_alpha: 1.0 - e,
        });
    }
    out
}

/// dnd kit drop slot: the slot whose midpoint the pointer has crossed, clamped to the row;
/// Start (slot 0) is never a target. None when the row cannot be reordered at all.
pub fn drop_slot(axis: i32, x0: i32, bw: i32, gap: i32, count: i32, apps_left: i32, lead: i32) -> Option<i32> {
    if count <= 1 || bw <= 0 || gap < 0 || axis < x0 || axis >= apps_left { return None; }
    Some(((axis - x0 + gap / 2) / (bw + gap) - lead).clamp(1, count - 1))
}

/// Motion glide step: the part of the remaining distance one frame covers, so the glide lasts
/// the same at any frame rate (0.3 for 16 ms). The first frame after a rest counts as 16 ms,
/// and a long hitch can never teleport the item.
pub fn glide_part(ms: u64) -> f32 {
    1.0 - 0.7f32.powf(if ms > 100 { 1.0 } else { ms.min(50) as f32 / 16.0 })
}

/// dnd kit placeholder shift: while item `from` is dragged over slot `to`, every item between
/// them shifts one slot toward the vacated place, eased by `t`; the dragged item and the rest
/// do not move. In slot units, so the caller multiplies by its slot size.
pub fn dnd_shift(index: usize, from: usize, to: usize, t: f32) -> f32 {
    let e = Bezier::GLIDE.eval(t);
    if from < to && index > from && index <= to { -e }
    else if to < from && index >= to && index < from { e }
    else { 0.0 }
}

/// Animate UI switch knob: position along the track (elastic arrival, clamped to the track so
/// the knob never pokes out) and how much wider it stretches mid-travel (1 at rest).
pub fn switch_pos(at: f32) -> f32 { Bezier::PRESS.eval(at).clamp(0.0, 1.0) }
pub fn switch_stretch(at: f32) -> f32 { 1.0 + 0.46 * (std::f32::consts::PI * clamp01(at)).sin().max(0.0) }

/// Animate UI loading sweep: where the busy piece sits on its track at `step` of `steps`,
/// eased in and out instead of jumping in equal hops; 0 first, 1 last, always moving forward.
pub fn loading_offset(step: u64, steps: u64) -> f32 {
    if steps <= 1 { return 0.0; }
    Bezier::GLIDE.eval((step % steps) as f32 / (steps - 1) as f32)
}

/// Liquid Glass rim: (alpha, stroke width, refraction px) for a rim segment `behind` of a turn
/// behind the travelling light's head (0 at the head, >= 0.2 at rest) and `topness` 0..1 for how
/// near the top edge it is, where light catches. The head refracts: the caller pulls the segment
/// that many px toward the card's centre, so the rim looks bent through glass, not just lit.
pub fn glass_edge(behind: f32, topness: f32) -> (f32, f32, f32) {
    let glow = if behind.is_finite() && behind < 0.20 {
        let k = 1.0 - behind.max(0.0) / 0.20;
        k * k
    } else { 0.0 };
    let alpha = (0.20 + 0.72 * glow + 0.10 * clamp01(topness) * (1.0 - glow)).min(0.94);
    (alpha, 1.0 + 1.3 * glow, 2.2 * glow)
}

/// Pastel liquid-glass iridescence (the reference video's cyan / pink / violet / mint), softened
/// so it can sit on WinRust's deep-black cards as a glow head, a switch track or a pill halo
/// without turning the theme light or glaring. Wraps seamlessly; hostile input lands on cyan.
pub fn pastel_glass(t: f32) -> (u8, u8, u8) {
    const STOPS: [(u8, u8, u8); 4] = [(125, 211, 252), (249, 168, 212), (196, 181, 253), (167, 243, 208)];
    let t = if t.is_finite() { t.rem_euclid(1.0) } else { 0.0 } * STOPS.len() as f32;
    let (i, f) = ((t as usize) % STOPS.len(), t.fract());
    let (a, b) = (STOPS[i], STOPS[(i + 1) % STOPS.len()]);
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
    (ch(a.0, b.0), ch(a.1, b.1), ch(a.2, b.2))
}

/// One bar of the media card's progress waveform: a fixed, uneven silhouette (it encodes the
/// real played fraction by which bars are lit, never fake audio levels) that breathes gently
/// while playing and sits low and still when paused. `phase` is turns of the breathing cycle.
pub fn wave_height(i: usize, phase: f32, playing: bool) -> f32 {
    let base = 0.45 + 0.30 * (i as f32 * 1.7).sin().abs() + 0.20 * (i as f32 * 0.6 + 1.3).sin().abs();
    if !playing || !phase.is_finite() {
        return (base * 0.55).clamp(0.15, 1.0);
    }
    (base * (0.82 + 0.18 * (std::f32::consts::TAU * (phase + i as f32 * 0.07)).sin())).clamp(0.15, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bezier_presets_land_and_stay_monotonic() {
        for c in [Bezier::SNAP, Bezier::GLIDE, Bezier::PRESS] {
            assert_eq!(c.eval(0.0), 0.0);
            assert_eq!(c.eval(1.0), 1.0);
            assert_eq!(c.eval(f32::NAN), 0.0);
            let mut prev = 0.0;
            for i in 0..=100 {
                let v = c.eval(i as f32 / 100.0);
                assert!(v >= prev - 0.02, "step {i}: {prev} -> {v}"); // PRESS may settle back a touch
                prev = v;
            }
        }
        assert!((Bezier::GLIDE.eval(0.5) - 0.5).abs() < 0.001, "symmetric");
        assert!(Bezier::SNAP.eval(0.5) > 0.8, "arriving decelerates");
        assert!(Bezier::PRESS.eval(0.7) > 1.0, "the knob overshoots a touch");
        // the popup spring: quick out, one small overshoot, settled exactly on the mark
        assert_eq!(pop_t(0.0), 0.0);
        assert_eq!(pop_t(DUR_POP_MS), 1.0);
        assert_eq!(pop_t(DUR_POP_MS * 3.0), 1.0);
        let top = (0..=100).map(|i| pop_t(DUR_POP_MS * i as f32 / 100.0)).fold(0.0f32, f32::max);
        assert!(top > 1.01 && top < 1.08, "one gentle overshoot, no bounce: {top}");
        assert!(pop_t(DUR_POP_MS * 0.4) > 0.85, "most of the way early, like a spring");
        let (alpha, scale, rise) = popup_frame(DUR_POP_MS);
        assert_eq!((alpha, scale, rise), (1.0, 1.0, 0.0));
        let (alpha, scale, rise) = popup_frame(0.0);
        assert_eq!((alpha, rise), (0.0, 1.0));
        assert!((scale - 0.96).abs() < 0.001);
        // flat control points (the Newton-hostile case) still solve by bisection
        let flat = Bezier { x1: 0.0, y1: 0.9, x2: 1.0, y2: 0.1 };
        assert!((flat.eval(0.5) - 0.5).abs() < 0.01);
        assert_eq!(press_flash(0.0), 1.0);
        assert_eq!(press_flash(1.0), 0.0);
    }

    #[test]
    fn digit_roll_aligns_sign_and_rolls_changed_digits() {
        let done = digit_roll(-9, 10, 1.0);
        assert_eq!(done.len(), 3, "sign column plus two digits");
        assert_eq!(done[0].ch, ' ');
        assert_eq!((done[1].ch, done[2].ch), ('1', '0'));
        assert!(done.iter().all(|s| s.alpha == 1.0 && s.dy == 0.0));
        let mid = digit_roll(42, 43, 0.5);
        assert_eq!(mid[0].ch, '4');
        assert_eq!(mid[0].dy, 0.0, "an unchanged digit sits still");
        assert!(mid[1].dy > 0.0 && mid[1].prev_dy < 0.0, "counting up rolls up");
        assert!(mid[1].alpha > 0.0 && mid[1].alpha < 1.0);
        let down = digit_roll(43, 42, 0.5);
        assert!(down[1].dy < 0.0, "counting down rolls the other way");
        let neg = digit_roll(5, -5, 1.0);
        assert_eq!(neg[0].ch, '-');
        assert_eq!(neg[0].alpha, 1.0);
        assert_eq!(digit_roll(9, 100, 0.0).len(), 3, "width is the wider side from the start");
    }

    #[test]
    fn dnd_slot_glide_and_placeholder_shift() {
        assert_eq!(drop_slot(0, 0, 40, 4, 5, 300, 0), Some(1), "Start is never a target");
        assert_eq!(drop_slot(299, 0, 40, 4, 5, 300, 0), Some(4));
        assert_eq!(drop_slot(10, 0, 40, 4, 1, 300, 0), None);
        assert_eq!(drop_slot(-1, 0, 40, 4, 5, 300, 0), None);
        let left = |ms: u64| (0..48 / ms).fold(1.0, |d, _| d * (1.0 - glide_part(ms)));
        assert!((left(16) - 0.343).abs() < 0.001);
        assert!((left(4) - left(16)).abs() < 0.001 && (left(8) - left(16)).abs() < 0.001);
        assert_eq!(glide_part(60_000), glide_part(16));
        assert_eq!(dnd_shift(2, 1, 3, 1.0), -1.0, "between items make room");
        assert_eq!(dnd_shift(1, 1, 3, 1.0), 0.0, "the dragged item itself");
        assert_eq!(dnd_shift(0, 3, 1, 1.0), 0.0);
        assert_eq!(dnd_shift(1, 3, 1, 1.0), 1.0);
        assert_eq!(dnd_shift(2, 1, 3, 0.0), 0.0);
    }

    #[test]
    fn switch_loading_and_glass_edge() {
        assert_eq!(switch_pos(0.0), 0.0);
        assert_eq!(switch_pos(1.0), 1.0);
        assert!((0..=100).all(|i| (0.0..=1.0).contains(&switch_pos(i as f32 / 100.0))), "never pokes out");
        assert_eq!(switch_stretch(0.0), 1.0);
        assert_eq!(switch_stretch(1.0), 1.0);
        assert!(switch_stretch(0.5) > 1.3, "the knob stretches mid-travel");
        assert_eq!(loading_offset(0, 8), 0.0);
        assert_eq!(loading_offset(7, 8), 1.0);
        let offs: Vec<f32> = (0..8).map(|s| loading_offset(s, 8)).collect();
        assert!(offs.windows(2).all(|w| w[0] < w[1]), "always moving forward: {offs:?}");
        let (a, w, r) = glass_edge(0.0, 0.0);
        assert!(a > 0.85 && w > 1.8 && r > 1.4, "the head is bright, wide and refracting");
        let (a, w, r) = glass_edge(1.0, 0.0);
        assert_eq!((w, r), (1.0, 0.0), "at rest it is a plain faint line");
        assert!(glass_edge(1.0, 1.0).0 > a, "the top edge catches more light");
        assert_eq!(pastel_glass(0.0), (125, 211, 252), "pastel cyan");
        assert_eq!(pastel_glass(0.25), (249, 168, 212), "pastel pink");
        assert_eq!(pastel_glass(1.0), pastel_glass(0.0), "wraps");
        assert_eq!(pastel_glass(f32::NAN), pastel_glass(0.0), "hostile input is safe");
        assert!((0..24).all(|i| (0.15..=1.0).contains(&wave_height(i, 0.3, true))));
        assert!(wave_height(3, 0.0, false) < wave_height(3, 0.0, true) || wave_height(3, 0.25, false) <= wave_height(3, 0.25, true));
        assert_eq!(wave_height(3, 0.0, false), wave_height(3, 9.0, false), "paused bars do not move");
        assert_ne!(wave_height(3, 0.0, true), wave_height(3, 0.25, true), "playing bars breathe");
        assert_eq!(stagger_t(2, 80.0, 40.0, 220.0), 0.0, "not started yet");
        assert_eq!(stagger_t(0, 220.0, 40.0, 220.0), 1.0);
    }

    #[test]
    fn duration_scale_is_ordered_and_speeds_match() {
        let tiers = [DUR_MICRO_MS, DUR_HOVER_MS, DUR_CLOSE_MS, DUR_PANEL_MS, DUR_OPEN_MS, DUR_PRESS_MS, DUR_DIGIT_MS];
        assert!(tiers.windows(2).all(|w| w[0] < w[1]), "one ordered scale: {tiers:?}");
        // an approach at approach_speed(d) covers ~95% of the way in d ms, at any frame rate
        for d in tiers {
            let left = (-approach_speed(d) * d / 1000.0).exp();
            assert!((left - 0.05).abs() < 0.01, "{d} ms leaves {left}");
        }
        assert!(SPRING_ISLAND.0 > SPRING_SOFT.0 && SPRING_ISLAND.1 > SPRING_SOFT.1);
        // a wide number still finishes every column inside the roll (the step shrinks)
        let wide = digit_roll(999_999_999, 1_000_000_000, 1.0);
        assert!(wide.iter().all(|s| s.alpha == 1.0 && s.dy == 0.0), "{wide:?}");
        let mid = digit_roll(999_999_999, 1_000_000_000, 0.5);
        assert!(mid.iter().any(|s| s.alpha > 0.0 && s.alpha < 1.0), "still rolling mid-way");
    }
}
