//! The Smooth style's glass islands: the apps, the status group and the clock each sit on their own
//! rounded glass card with no outer frame around the bar (paint::bar presents the bar's own background
//! fully clear in this style), the way fursonek/smooth splits its bar into floating islands.
//! Pure paint: layout and hit testing stay the bar's own, so nothing moves when the style changes.
use super::*;

/// The island cards behind the bar's groups, drawn before any content.
pub(super) unsafe fn islands(dc: HDC, l: &Layout, w: i32, h: i32) {
    if !smooth_style() {
        return;
    }
    // The bar is 8 px taller in this style (geometry::bar_h): the cards keep 5 px of air to the bar's
    // edges and the icons a full button inset inside the card, so no icon touches a rounded corner.
    let (top, bot) = (sc(5), h - sc(5));
    let card = |left: i32, right: i32| {
        if right - left > sc(24) {
            let r = RECT { left, top, right, bottom: bot };
            mac::wash(dc, r, 0.14, sc(18)); // the glass card (a touch stronger: no outer frame behind it)
            // a soft top highlight, one step in: the island's rim catching the light
            mac::wash(dc, RECT { left: left + sc(1), top: top + sc(1), right: right - sc(1), bottom: top + sc(2) }, 0.16, sc(1));
        }
    };
    card(sc(5), l.apps.0 - sc(8)); // Start and the apps
    card(l.apps.0 - sc(2), l.sys.1 + sc(2)); // tray, widget pills, language, wifi, volume, battery
    card(l.power.0 - sc(2), (l.clock.1 + sc(5)).min(w - sc(5))); // power keys and the clock
}
