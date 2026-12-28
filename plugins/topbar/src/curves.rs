//! The shared window-transition curves, pure so the rules test on any host.

/// The shared window-transition curves (learned from Windows 11 / macOS / Smooth, written here):
/// things arriving decelerate hard and settle (ease-out), things leaving accelerate away
/// (ease-in), and a panel rising from the bar overshoots a touch and comes back (ease-out-back,
/// the spring feel without a spring integrator to blow up on a late frame). One set of curves
/// for every open / close / switch, so the whole shell moves with one hand.
pub(crate) fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

pub(crate) fn ease_in_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t
}

/// Ease-out with a small overshoot past 1 near the end, settling exactly on 1: a panel's rise
/// goes a pixel or two past its place and back, as a spring would. For positions, not opacity.
pub(crate) fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let u = t - 1.0;
    1.0 + 2.2 * u * u * u + 1.2 * u * u
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transition_curves_land_and_stay_sane() {
        for f in [ease_out_cubic, ease_in_cubic, ease_out_back] {
            assert_eq!(f(0.0), 0.0);
            assert_eq!(f(1.0), 1.0);
            assert_eq!(f(-1.0), 0.0, "clamped below");
            assert_eq!(f(2.0), 1.0, "clamped above");
        }
        // arriving decelerates: most of the way early; leaving accelerates: most of it late
        assert!(ease_out_cubic(0.5) > 0.8);
        assert!(ease_in_cubic(0.5) < 0.2);
        // the rise overshoots a touch, never wildly, and is back on the mark at the end
        let top = (0..=100).map(|i| ease_out_back(i as f32 / 100.0)).fold(0.0, f32::max);
        assert!(top > 1.0 && top < 1.05, "{top}");
        // opacity curves never go backwards
        for f in [ease_out_cubic, ease_in_cubic] {
            let mut prev = 0.0;
            for i in 0..=100 {
                let v = f(i as f32 / 100.0);
                assert!(v >= prev, "step {i}");
                prev = v;
            }
        }
    }
}
