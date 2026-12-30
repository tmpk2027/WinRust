//! The shared window-transition curves, pure so the rules test on any host.

/// The shared window-transition curves (learned from Windows 11 / macOS / Smooth, written here):
/// things arriving decelerate hard and settle (ease-out), things leaving accelerate away
/// (ease-in), and a panel rising from the bar overshoots a touch and comes back (ease-out-back,
/// the spring feel without a spring integrator to blow up on a late frame). One set of curves
/// for every open / close / switch, so the whole shell moves with one hand.
/// How long a panel takes to grow out of the bar, and to sink back into it. Closing is quicker:
/// leaving should never make the user wait (the Refract feel: one part of the bar becomes the
/// panel, and changing your mind halfway turns the same animation around).
pub(crate) const OPEN_MS: f32 = winrust_common::ui_anim::DUR_POP_MS;
pub(crate) const CLOSE_MS: f32 = winrust_common::ui_anim::DUR_CLOSE_MS;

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
    // the one popup spring (common::ui_anim::POP): panels, menus and drop-downs share it
    winrust_common::ui_anim::Bezier::POP.eval(t)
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

/// How far a panel at progress `p` still sits tucked toward the bar, of `travel` px: the one
/// offset every phase shares (opening, closing, resuming a fade-out, settling after a move), so
/// reversing mid-flight never jumps. It is the ease-out-back rise read through the same
/// backdating the opacity uses, overshooting a touch past the resting place near the end.
pub(crate) fn panel_offset(p: f32, travel: f32) -> f32 {
    (1.0 - ease_out_back(backdate_ms(p) as f32 / OPEN_MS)) * travel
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

    #[test]
    fn panel_offset_is_continuous_through_a_reversal() {
        // tucked the whole travel at p=0, home at p=1, a touch past home (spring) just before
        assert_eq!(panel_offset(0.0, 14.0), 14.0);
        assert_eq!(panel_offset(1.0, 14.0), 0.0);
        let past = (0..=100).map(|i| panel_offset(i as f32 / 100.0, 14.0)).fold(0.0f32, f32::min);
        assert!(past < 0.0 && past > -1.6, "{past}");
        // no step anywhere: opening, closing and resuming all read this one function of p,
        // so the offset at a given progress is the same whichever way the panel is moving
        let mut prev = panel_offset(0.0, 14.0);
        for i in 1..=1000 {
            let v = panel_offset(i as f32 / 1000.0, 14.0);
            assert!((v - prev).abs() < 0.3, "step {i}: {prev} -> {v}"); // backdating truncates to whole ms
            prev = v;
        }
        // and it agrees with the rise the opening timer computes from elapsed time
        for ms in [0u64, 60, 120, 200, 240] {
            let by_time = (1.0 - ease_out_back(ms as f32 / OPEN_MS)) * 14.0;
            assert!((panel_offset(open_progress(ms), 14.0) - by_time).abs() < 0.2, "{ms}");
        }
    }
}
