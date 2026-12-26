//! The Smooth style's glass islands: the apps, the status group and the clock each sit on their own
//! rounded glass card over the bar's frosted base, the way fursonek/smooth splits its bar into islands.
//! Pure paint: layout and hit testing stay the bar's own, so nothing moves when the style changes.
use super::*;

/// The island cards behind the bar's groups, drawn before any content.
pub(super) unsafe fn islands(dc: HDC, l: &Layout, w: i32, h: i32) {
    if !smooth_style() {
        return;
    }
    let (top, bot) = (sc(3), h - sc(3));
    let card = |left: i32, right: i32| {
        if right - left > sc(24) {
            mac::wash(dc, RECT { left, top, right, bottom: bot }, 0.08, sc(20));
        }
    };
    card(sc(3), l.apps.0 - sc(8)); // Start and the apps
    card(l.apps.0 - sc(2), l.sys.1 + sc(2)); // tray, widget pills, language, wifi, volume, battery
    card(l.power.0 - sc(2), (l.clock.1 + sc(3)).min(w - sc(3))); // power keys and the clock
}
