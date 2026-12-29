//! The shared window-transition curves, pure so the rules test on any host.

/// The shared window-transition curves (learned from Windows 11 / macOS / Smooth, written here):
/// things arriving decelerate hard and settle (ease-out), things leaving accelerate away
/// (ease-in), and a panel rising from the bar overshoots a touch and comes back (ease-out-back,
/// the spring feel without a spring integrator to blow up on a late frame). One set of curves
/// for every open / close / switch, so the whole shell moves with one hand.
/// How long a panel takes to grow out of the bar, and to sink back into it. Closing is quicker:
/// leaving should never make the user wait (the Refract feel: one part of the bar becomes the
/// panel, and changing your mind halfway turns the same animation around).
pub(crate) const OPEN_MS: f32 = 240.0;
pub(crate) const CLOSE_MS: f32 = 170.0;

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
    1.0 + 2.7 * u * u * u + 1.7 * u * u
}


/// Opening progress (opacity) after `elapsed_ms`: the one place the open timing lives.
pub(crate) fn open_progress(elapsed_ms: u64) -> f32 {
    ease_out_cubic(elapsed_ms as f32 / OPEN_MS)
}

/// How far into the opening a panel already at progress `p` is, in ms: reopening a panel that
/// was still fading out resumes from where it was instead of restarting from invisible, so the
/// animation turns around mid-flight with no jump.
pub(crate) fn backdate_ms(p: f32) -> u64 {
    let p = p.clamp(0.0, 1.0);
    ((1.0 - (1.0 - p).cbrt()) * OPEN_MS) as u64
}

/// Opacity while closing from progress `from` (a panel caught mid-opening starts its fade from
/// where it actually was, never flashing back to opaque first).
pub(crate) fn closing_alpha(from: f32, t: f32) -> f32 {
    from.clamp(0.0, 1.0) * (1.0 - ease_in_cubic(t))
}

/// How long a close from progress `from` takes: a barely-open panel is gone quickly.
pub(crate) fn close_ms(from: f32) -> f32 {
    (CLOSE_MS * from.clamp(0.0, 1.0)).max(70.0)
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
        assert!(top > 1.0 && top < 1.11, "{top}");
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

    #[test]
    fn reversing_mid_flight_has_no_jump() {
        // reopening at any fade-out opacity resumes at that same opacity
        for p in [0.0, 0.25, 0.5, 0.9, 1.0] {
            let resumed = open_progress(backdate_ms(p));
            assert!((resumed - p).abs() < 0.02, "{p} -> {resumed}");
        }
        // closing caught mid-opening starts from there and only fades down
        assert_eq!(closing_alpha(0.4, 0.0), 0.4);
        assert_eq!(closing_alpha(0.4, 1.0), 0.0);
        assert!(close_ms(0.2) < close_ms(1.0));
        assert_eq!(close_ms(1.0), CLOSE_MS);
    }
}
