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
/// The Smooth capsule geometry every non-bar surface shares (diameter semantics, like the radii
/// above): a panel's corner, a capsule's corner, the air between capsules and the inset of the
/// first capsule from the panel edge. Painters scale these with their own `sc()`/`p()`.
pub const PANEL_RADIUS_D: i32 = 48; // matches the flyout window region: paint and clicks share the corner
pub const CAPSULE_RADIUS_D: i32 = 24;
pub const CAPSULE_GAP: i32 = 8;
pub const CAPSULE_INSET: i32 = 12;
const _: () = assert!(CAPSULE_RADIUS_D < PANEL_RADIUS_D && CAPSULE_GAP < CAPSULE_INSET);

/// State tints, one ladder for every surface: how strongly a row or capsule answers the
/// pointer. ALPHA_* is an overlay of the foreground colour (Settings rows); MIX_* is how far
/// a ground moves towards the accent (flyout tiles, Explorer nav). Hover whispers, selection
/// speaks, press confirms: each step is visibly stronger than the one before, and no surface
/// invents its own in-between value.
pub const ALPHA_HOVER: f32 = 0.07;
pub const ALPHA_SELECTED: f32 = 0.12;
pub const ALPHA_PRESS: f32 = 0.18;
pub const MIX_SELECTED: f32 = 0.20;
pub const MIX_PRESS: f32 = 0.30;
const _: () = assert!(0.0 < ALPHA_HOVER && ALPHA_HOVER < ALPHA_SELECTED && ALPHA_SELECTED < ALPHA_PRESS && ALPHA_PRESS < 1.0);
const _: () = assert!(0.0 < MIX_SELECTED && MIX_SELECTED < MIX_PRESS && MIX_PRESS < 1.0);

/// Spacing rhythm, logical px before the painter's own scaling: multiples of 4 only, so
/// insets and gaps line up across surfaces instead of drifting by a pixel or two per painter.
pub const SPACE_XS: i32 = 4;
pub const SPACE_SM: i32 = 8;
pub const SPACE_MD: i32 = 12;
pub const SPACE_LG: i32 = 16;
pub const SPACE_XL: i32 = 24;
pub const SPACE_XXL: i32 = 32;

/// One shadow tier: how far below its surface it sits and how strong it is on a dark or a
/// light ground (an overlay alpha, or a mix factor where the painter blends colours).
/// Cards rest on the panel (SHADOW_CARD); popups float above it (SHADOW_POPUP, drawn as
/// SHADOW_POPUP_SPREADS stacked layers, widest first, so the edge falls off softly).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow { pub dy: i32, pub dark: f32, pub light: f32 }
impl Shadow {
    pub fn strength(self, light: bool) -> f32 { if light { self.light } else { self.dark } }
}
pub const SHADOW_CARD: Shadow = Shadow { dy: 2, dark: 0.16, light: 0.16 };
pub const SHADOW_POPUP: Shadow = Shadow { dy: 3, dark: 0.13, light: 0.05 };
pub const SHADOW_POPUP_SPREADS: [i32; 3] = [5, 3, 1];
const _: () = assert!(SHADOW_POPUP.dy > SHADOW_CARD.dy && SHADOW_POPUP.light < SHADOW_POPUP.dark);

/// Corner diameter for a capsule `height` px tall: fully round ends on short pills, capped at
/// the panel radius on tall cards so a big card never turns into a lozenge. Never negative,
/// never wider than the capsule is tall (an over-wide arc is what clipped panel corners).
pub fn capsule_radius_d(height: i32) -> i32 {
    height.clamp(0, PANEL_RADIUS_D)
}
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
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
    rgb(ch(a.0, b.0), ch(a.1, b.1), ch(a.2, b.2))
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
    fn capsule_radius_is_round_on_pills_and_capped_on_cards() {
        assert_eq!(capsule_radius_d(36), 36);
        assert_eq!(capsule_radius_d(48), 48);
        assert_eq!(capsule_radius_d(28), 28);
        assert_eq!(capsule_radius_d(400), PANEL_RADIUS_D);
        assert_eq!(capsule_radius_d(-5), 0);
    }

    #[test]
    fn state_tints_climb_one_ladder() {
        // the ladder itself is asserted at compile time above; here the steps stay visible
        assert!(std::hint::black_box(ALPHA_SELECTED) - ALPHA_HOVER >= 0.04 && ALPHA_PRESS - ALPHA_SELECTED >= 0.04);
        assert!(std::hint::black_box(MIX_PRESS) - MIX_SELECTED >= 0.08);
    }

    #[test]
    fn spacing_keeps_the_four_pixel_rhythm() {
        let spaces = [SPACE_XS, SPACE_SM, SPACE_MD, SPACE_LG, SPACE_XL, SPACE_XXL];
        assert!(spaces.iter().all(|s| s % 4 == 0));
        assert!(spaces.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(CAPSULE_GAP, SPACE_SM);
        assert_eq!(CAPSULE_INSET, SPACE_MD);
    }

    #[test]
    fn shadows_float_higher_and_stay_soft() {
        for s in [SHADOW_CARD, SHADOW_POPUP] {
            assert!(s.strength(false) > 0.0 && s.strength(false) < 0.5);
            assert!(s.strength(true) > 0.0 && s.strength(true) < 0.5);
        }
        assert!(SHADOW_POPUP.strength(true) < SHADOW_POPUP.strength(false), "a light ground needs less shadow");
        assert!(SHADOW_POPUP_SPREADS.windows(2).all(|w| w[0] > w[1] && w[1] > 0));
    }

    #[test]
    fn flow_colour_hits_stops_and_wraps() {
        assert_eq!(flow_colour(0.0), rgb(45, 212, 255));
        assert_eq!(flow_colour(0.25), rgb(139, 92, 246));
        assert_eq!(flow_colour(1.0), flow_colour(0.0));
        assert_eq!(flow_colour(-0.75), flow_colour(0.25));
    }
}
