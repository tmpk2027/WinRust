//! The Smooth family's capsules (own code, after the floating-island look of fursonek/smooth's
//! shell): Start/quick keys, apps, tray, widgets, language/system status, power and clock each
//! sit on their own deep-black (Colour glow) or dark-glass (Smooth) capsule with a clear gap
//! between neighbours and no outer frame (the bar background is fully clear in these styles).
//! The same capsule surface backs the secondary bars, the vertical bars and the flyout/menu
//! panels, so every menu surface reads as one family. Pure paint: layout and hit testing stay
//! exactly where they were, so nothing moves or stops taking clicks when the style changes —
//! a capsule is drawn inside its group's existing span, shrinking into the buttons' own air
//! where two groups stand too close for the full gap.
use super::*;
use super::capsule::{capsule, capsule_spans, cluster_spans};

/// How often the rim is repainted while it flows: ~30 fps, paced by the screen
/// (`frames::next`, re-asked until `flow_due`) instead of a 33 ms `SetTimer`, which is
/// low-priority, coalesces under load and beats against 60/120/144 Hz — the head then
/// jumped unevenly however cheap the rim draw is. At 10 fps it jumped several px a
/// frame and read as stutter. Hidden/fullscreen bars run no timer.
pub(crate) const FLOW_STEP_MS: u64 = 28;
/// The rim's step while nobody is touching the bar: still moving (the phase is the
/// clock's, so the head travels at the same speed in fewer, larger steps), at about
/// half the repaint rate. A full-bar repaint 30x a second for a decoration nobody is
/// interacting with was the idle cost; hover/flyout/drag bring the smooth step back.
pub(crate) const FLOW_IDLE_STEP_MS: u64 = 56;

/// The flow step for this moment: smooth while interacting, idle otherwise. Pure.
pub(crate) fn flow_step_ms(interacting: bool) -> u64 {
    if interacting { FLOW_STEP_MS } else { FLOW_IDLE_STEP_MS }
}

/// Whether a flow repaint is due: the first one at once, then at most one per step.
/// Pure, so the pacing is tested without a screen.
pub(crate) fn flow_due_step(last: u64, now: u64, step_ms: u64) -> bool {
    last == 0 || now.saturating_sub(last) >= step_ms
}

/// How long to sleep before asking the screen again when a frame came early: waking on every
/// vsync (up to 165/s per bar) just to find the step not due yet is kernel idle spin. Sleep
/// until just before the step, then one screen-paced ask lands the repaint on a frame.
/// 0 means due now (or close enough that the screen ask is the wait).
pub(crate) fn flow_wait_step(last: u64, now: u64, step_ms: u64) -> u32 {
    if flow_due_step(last, now, step_ms) { return 0; }
    (step_ms - now.saturating_sub(last)).saturating_sub(4) as u32
}


/// The primary bar's group content spans along its axis, in bar order: the Start/quick cluster(s),
/// apps, tray, widgets, language/system status, power, clock. Empty groups leave no capsule.
/// The gear, the lead keys (search, Task View, recycle bin) and Start form one capsule while
/// they stand together; a detached gear (or Start pinned to the corner) gets its own, instead
/// of one capsule stretched over the empty middle of the bar.
fn group_spans(l: &Layout) -> Vec<(i32, i32)> {
    let mut quick: Vec<(i32, i32)> = Vec::new();
    if gear_on_bar() {
        quick.push((l.gear_x, l.gear_x + sc(GEAR_X.1)));
    }
    for k in [SEARCH, TASKVIEW, TRASH, TOOLS] {
        if let Some(at) = l.lead_pos(k) {
            let slots = lead_keys().iter().filter(|&&x| x == k).count() as i32;
            quick.push((at, at + slots * (l.bw + l.gap) - l.gap));
        }
    }
    quick.push((l.start_x, l.start_x + l.btn_width(0)));
    let mut groups = cluster_spans(&quick, sc(18));
    let n = primary_n() as i32;
    if n > 1 {
        groups.push((l.btn_pos(1), l.btn_pos(n - 1) + l.btn_width(n - 1)));
    }
    if l.apps.1 > l.apps.0 {
        groups.push(l.apps); // the tray (chevron and kept icons)
    }
    let wid_end = l.wid.1 - argus::width(); // the Argus strip after the widgets is its own window
    if wid_end > l.wid.0 {
        groups.push((l.wid.0, wid_end));
    }
    if l.sys.1 > l.sys.0 {
        groups.push(l.sys); // language, wifi, volume, battery, devices, USB
    }
    if l.power.1 > l.power.0 {
        groups.push(l.power);
    }
    if l.clock.1 > l.clock.0 {
        groups.push(l.clock);
    }
    groups.sort_unstable();
    groups
}

/// The capsules behind the primary bar's groups, drawn before any content. `clip` (the widget
/// strip repaint) skips capsules wholly outside it instead of redrawing every rim per pill tick.
pub(super) unsafe fn islands(dc: HDC, l: &Layout, w: i32, h: i32) {
    islands_in(dc, l, w, h, None);
}

pub(super) unsafe fn islands_in(dc: HDC, l: &Layout, w: i32, h: i32, clip: Option<(i32, i32)>) {
    if !smooth_style() {
        return;
    }
    // the bar is 8 px taller in this style (geometry::bar_h): capsules keep 5 px of air to its
    // edges, and a pill radius (half the capsule height) so the ends are fully round
    let (top, bot) = (sc(5), h - sc(5));
    for (a, b) in capsule_spans(&group_spans(l), sc(6), sc(12), sc(28), sc(4), w - sc(4)) {
        if clip.is_some_and(|(x0, x1)| b < x0 || a > x1) {
            continue;
        }
        capsule(dc, RECT { left: a, top, right: b, bottom: bot }, (bot - top) / 2);
    }
}

/// The vertical primary bar's capsules: the same groups along the height, inset from both edges.
pub(super) unsafe fn islands_vert(dc: HDC, l: &Layout, cr: RECT) {
    if !smooth_style() {
        return;
    }
    let (left, right) = (sc(4), cr.right - sc(4));
    for (a, b) in capsule_spans(&group_spans(l), sc(6), sc(12), sc(28), sc(4), cr.bottom - sc(4)) {
        capsule(dc, RECT { left, top: a, right, bottom: b }, sc(18));
    }
}

/// Capsules for a secondary bar from its group content spans along the axis (`vert`: along the
/// height, inset from the sides; otherwise along the width, 5 px of air top and bottom).
pub(crate) unsafe fn second_capsules(dc: HDC, content: &[(i32, i32)], axis: i32, cross: i32, vert: bool) {
    if !smooth_style() {
        return;
    }
    for (a, b) in capsule_spans(content, sc(6), sc(12), sc(28), sc(4), axis - sc(4)) {
        if vert {
            capsule(dc, RECT { left: sc(4), top: a, right: cross - sc(4), bottom: b }, sc(18));
        } else {
            let (top, bot) = (sc(5), cross - sc(5));
            capsule(dc, RECT { left: a, top, right: b, bottom: bot }, (bot - top) / 2);
        }
    }
}

/// Whether the rim light should be moving now: Colour glow at Premium liquid quality (motion
/// on, transparency on, no contrast theme, no battery saver), bar shown, no fullscreen app.
/// Otherwise the rim is a still line and no timer runs, so hidden bars cost nothing.
pub(crate) unsafe fn flowing(hwnd: HWND) -> bool {
    use winrust_common::{motion, ui_anim::{liquid_quality, LiquidQuality}};
    let premium = liquid_quality(motion::enabled(), motion::transparency(), motion::high_contrast(), winrust_common::power_mode::battery_saver()) == LiquidQuality::Premium;
    glow_style() && premium && !motion::glass_solid() && IsWindowVisible(hwnd) != 0 && !FULLSCREEN.load(Relaxed) && crate::awake() && !crate::settling()
}

/// The dnd drop indicator: while a button is dragged, a pastel iridescent line marks the slot
/// edge it would land on (the neighbours already glide apart), so the landing place is visible
/// before the drop instead of guessed from the gap. Nothing when it would land back home.
pub(super) unsafe fn drop_line(dc: HDC, l: &Layout, button: &DragButton, cur_x: i32, top: i32, bot: i32) {
    let n = primary_n() as i32;
    let from = (1..n).find(|&i| button_key(i).as_ref() == Some(button));
    let target = (1..n).min_by_key(|&i| (l.btn_pos(i) + l.btn_width(i) / 2 - cur_x).abs());
    let (Some(from), Some(target)) = (from, target) else { return };
    if target == from {
        return;
    }
    let x = if target > from { l.btn_pos(target) + l.btn_width(target) + l.gap / 2 } else { l.btn_pos(target) - l.gap / 2 };
    let (pr, pg, pb) = winrust_common::ui_anim::pastel_glass(winrust_common::style::flow_phase());
    let w = sc(3).max(2);
    unsafe { fill(dc, RECT { left: x - w / 2, top: top + sc(4), right: x - w / 2 + w, bottom: bot - sc(4) }, rgb(pr, pg, pb), w) };
}


#[cfg(test)]
mod flow_tests {
    use super::{flow_due_step, flow_step_ms, flow_wait_step, FLOW_IDLE_STEP_MS, FLOW_STEP_MS};

    #[test]
    fn flow_repaints_are_paced_not_bursty() {
        assert!(flow_due_step(0, 10_000, FLOW_STEP_MS), "the first frame goes at once");
        assert!(!flow_due_step(10_000, 10_000 + FLOW_STEP_MS - 1, FLOW_STEP_MS), "a vsync early waits");
        assert!(flow_due_step(10_000, 10_000 + FLOW_STEP_MS, FLOW_STEP_MS), "due on the step");
        assert!(flow_due_step(10_000, 60_000, FLOW_STEP_MS), "after a rest it goes at once, no catch-up burst");
        assert_eq!(flow_wait_step(10_000, 10_000, FLOW_STEP_MS), (FLOW_STEP_MS - 4) as u32, "early frame sleeps instead of waking every vsync");
        assert_eq!(flow_wait_step(10_000, 10_000 + FLOW_STEP_MS - 4, FLOW_STEP_MS), 0, "close to due: the screen ask is the wait");
        assert_eq!(flow_wait_step(0, 10_000, FLOW_STEP_MS), 0);
    }

    #[test]
    fn an_untouched_bar_flows_at_half_rate() {
        assert_eq!(flow_step_ms(true), FLOW_STEP_MS);
        assert_eq!(flow_step_ms(false), FLOW_IDLE_STEP_MS);
        const { assert!(FLOW_IDLE_STEP_MS >= FLOW_STEP_MS * 2) }; // idle is a real saving, not a nudge
        assert!(!flow_due_step(10_000, 10_000 + FLOW_STEP_MS, FLOW_IDLE_STEP_MS), "the smooth step is not due yet when idle");
        assert!(flow_due_step(10_000, 10_000 + FLOW_IDLE_STEP_MS, FLOW_IDLE_STEP_MS));
        assert_eq!(flow_wait_step(10_000, 10_000, FLOW_IDLE_STEP_MS), (FLOW_IDLE_STEP_MS - 4) as u32);
    }
}
