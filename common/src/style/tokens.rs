//! Shared UI tokens: the one place for the colour-glow stops, corner radii and motion durations,
//! so every surface (bar islands, panels, Settings, Explorer, store) flows with the same colours
//! at the same speed instead of copying the numbers. Pure logic, tested anywhere.
use super::palette::rgb;

/// The iridescent stops of the colour glow: cyan -> violet -> magenta -> orange -> cyan.
pub const GLOW_STOPS: [(u8, u8, u8); 4] = [(45, 212, 255), (139, 92, 246), (236, 72, 200), (251, 146, 60)];
/// One full pass of the flowing light, ms. Every surface uses this period and a clock phase,
/// so separate windows stay in step.
pub const FLOW_MS: u64 = 9000;
/// Corner radii (diameter semantics at the GDI+ call sites: the value is the arc's diameter).
pub const RADIUS_SM: i32 = 8;
pub const RADIUS_MD: i32 = 12;
pub const RADIUS_LG: i32 = 16;
pub const RADIUS_XL: i32 = 20;
/// Motion durations, ms: the ui_anim duration scale, in whole ms for timer-style callers.
pub const MOTION_MICRO_MS: u64 = crate::ui_anim::DUR_MICRO_MS as u64;
pub const MOTION_HOVER_MS: u64 = crate::ui_anim::DUR_HOVER_MS as u64;
pub const MOTION_OPEN_MS: u64 = crate::ui_anim::DUR_OPEN_MS as u64;
pub const MOTION_CLOSE_MS: u64 = crate::ui_anim::DUR_CLOSE_MS as u64;
pub const MOTION_PANEL_MS: u64 = crate::ui_anim::DUR_PANEL_MS as u64;
pub const MOTION_PRESS_MS: u64 = crate::ui_anim::DUR_PRESS_MS as u64;
pub const MOTION_DIGIT_MS: u64 = crate::ui_anim::DUR_DIGIT_MS as u64;

/// The glow colour at fraction `t` of the cycle (wraps), blended smoothly between stops.
pub fn flow_colour(t: f32) -> u32 {
    let t = t.rem_euclid(1.0) * GLOW_STOPS.len() as f32;
    let (i, f) = ((t as usize) % GLOW_STOPS.len(), t.fract());
    let (a, b) = (GLOW_STOPS[i], GLOW_STOPS[(i + 1) % GLOW_STOPS.len()]);
    crate::ui_kit::blend_rgb(rgb(a.0, a.1, a.2), rgb(b.0, b.1, b.2), f)
}

/// The shared flow phase right now: clock-based, still when Windows animations are off.
pub fn flow_phase() -> f32 {
    if crate::motion::enabled() {
        (super::cache::now_ms() % FLOW_MS) as f32 / FLOW_MS as f32
    } else {
        0.35
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flow_colour_hits_stops_and_wraps() {
        assert_eq!(flow_colour(0.0), rgb(45, 212, 255));
        assert_eq!(flow_colour(0.25), rgb(139, 92, 246));
        assert_eq!(flow_colour(1.0), flow_colour(0.0));
        assert_eq!(flow_colour(-0.75), flow_colour(0.25));
    }
}
