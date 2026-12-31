//! Smooth multi-capsule layout for the resting / compact island: the clock (or the timer
//! countdown), the live activity (music, PC stats), the status (mic/camera, unread
//! notifications, battery) and the quick buttons each sit on their own floating capsule
//! with real gaps between them, the way Smooth splits its bar into islands. Opening the
//! island springs the gaps shut (`State::split` 1 -> 0) and the capsules merge into the
//! one expanded panel; closing splits them apart again. Pure geometry, host-tested:
//! drawing (compact.rs) and hit-testing (wnd.rs) share these rects, so what is seen is
//! exactly what is clickable, and the gaps belong to whatever is under the island.

use super::*;

/// The air between neighbouring capsules, logical px (at full split).
pub(super) const GAP: f32 = 14.0; // air between sections inside the one top island

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Cap {
    Clock,   // the time, or the running timer's countdown
    Music,   // equalizer + the playing track's title
    Stats,   // CPU / RAM / GPU / network (IslandStats)
    Download, // a file downloading into Downloads: name and size, click locates it
    Privacy, // microphone / camera in use
    Unread,  // bell + how many notifications wait
    Battery, // charge percent (only where there is a battery)
    Quick,   // next sound output / screenshot / timer: real buttons, clickable at rest
}

/// What the compact island has to show right now; every flag is a real reading, so a
/// capsule exists only while its data does.
#[derive(Clone, Copy, Default)]
pub(super) struct Input {
    pub timer: bool,
    pub music: bool,   // a track is playing
    pub stats: bool,   // IslandStats asked for
    pub download: bool, // a download is changing size in Downloads
    pub privacy: bool, // mic or camera in use
    pub unread: bool,  // notifications wait unread
    pub battery: bool, // the machine has a battery
    pub quick: bool,   // the island is on and not over a maximized window's title bar
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Capsule {
    pub kind: Cap,
    pub x: f32, // logical px from the window's left, at full split and target width
    pub w: f32,
}

fn width(kind: Cap, timer: bool) -> f32 {
    match kind {
        Cap::Clock => if timer { 88.0 } else { 92.0 },
        Cap::Music => 168.0,
        Cap::Stats => 308.0,
        Cap::Download => 176.0,
        Cap::Privacy => 140.0,
        Cap::Unread => 68.0,
        Cap::Battery => 74.0,
        Cap::Quick => 102.0,
    }
}

/// The capsules for this moment, left to right. Music wins the activity slot over the
/// stats (a playing track is the news; the stats wait), privacy wins the status slot
/// over the unread count, which wins over the battery: one capsule per kind of news,
/// never a capsule with nothing true to say.
pub(super) fn plan(i: Input) -> Vec<Capsule> {
    let mut kinds = vec![Cap::Clock];
    if i.music {
        kinds.push(Cap::Music);
    } else if i.stats {
        kinds.push(Cap::Stats);
    }
    if i.download {
        kinds.push(Cap::Download);
    }
    if i.privacy {
        kinds.push(Cap::Privacy);
    } else if i.unread {
        kinds.push(Cap::Unread);
    } else if i.battery && !i.stats {
        kinds.push(Cap::Battery);
    }
    if i.quick {
        kinds.push(Cap::Quick);
    }
    let mut x = 0.0;
    kinds.into_iter().map(|kind| {
        let w = width(kind, i.timer);
        let c = Capsule { kind, x, w };
        x += w + GAP;
        c
    }).collect()
}

/// The compact island's target width for a plan (capsules plus the gaps between them).
pub(super) fn total(caps: &[Capsule]) -> f32 {
    caps.last().map_or(COMPACT.0, |c| c.x + c.w)
}

/// A capsule's rect in window px while the island springs: `lw`/`lh` are the window's
/// current logical size, `split` 0 (merged into one pill/panel) .. 1 (fully apart).
/// Widths scale with the window so the morph to the expanded panel (or a HUD) carries
/// the capsules with it, and the gap opens with `split` instead of popping.
pub(super) fn rect(caps: &[Capsule], index: usize, lw: f32, lh: f32, split: f32) -> RECT {
    let Some(c) = caps.get(index) else { return RECT { left: 0, top: 0, right: 0, bottom: 0 } };
    let split = split.clamp(0.0, 1.0);
    let gaps = GAP * split * caps.len().saturating_sub(1) as f32;
    let sum: f32 = caps.iter().map(|k| k.w).sum();
    let scale = if sum > 0.0 { ((lw - gaps).max(0.0)) / sum } else { 1.0 };
    let before: f32 = caps[..index].iter().map(|k| k.w).sum();
    let x = before * scale + GAP * split * index as f32;
    let w = c.w * scale;
    RECT { left: sc(x.round() as i32), top: 0, right: sc((x + w).round() as i32), bottom: sc(lh.round() as i32) }
}

/// One kind's rect in window px, when that capsule is in the plan.
pub(super) fn rect_of(caps: &[Capsule], kind: Cap, lw: f32, lh: f32, split: f32) -> Option<RECT> {
    caps.iter().position(|c| c.kind == kind).map(|i| rect(caps, i, lw, lh, split))
}

/// The quick capsule's three buttons in window px (output, screenshot, timer), the
/// same rects compact.rs draws. Empty when there is no quick capsule.
pub(super) fn quick_buttons(caps: &[Capsule], lw: f32, lh: f32, split: f32) -> Vec<(RECT, Btn)> {
    let Some(q) = caps.iter().position(|c| c.kind == Cap::Quick) else { return Vec::new() };
    let r = rect(caps, q, lw, lh, split);
    let (pad, bw) = (sc(9), sc(24));
    let top = (r.bottom - r.top - bw) / 2;
    [Btn::Output, Btn::Shot, Btn::Timer].into_iter().enumerate().map(|(i, b)| {
        let x = r.left + pad + i as i32 * (bw + sc(6));
        (RECT { left: x, top, right: x + bw, bottom: top + bw }, b)
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(caps: &[Capsule]) -> Vec<Cap> {
        caps.iter().map(|c| c.kind).collect()
    }

    #[test]
    fn capsules_only_for_real_data() {
        // a desktop at rest: the clock and the quick buttons, nothing invented
        assert_eq!(kinds(&plan(Input { quick: true, ..Default::default() })), [Cap::Clock, Cap::Quick]);
        // music + unread on a laptop: four capsules, battery yields to the unread count
        let i = Input { music: true, unread: true, battery: true, quick: true, ..Default::default() };
        assert_eq!(kinds(&plan(i)), [Cap::Clock, Cap::Music, Cap::Unread, Cap::Quick]);
        // privacy outranks unread; music outranks stats; covered drops the quick capsule
        let i = Input { music: true, stats: true, privacy: true, unread: true, ..Default::default() };
        assert_eq!(kinds(&plan(i)), [Cap::Clock, Cap::Music, Cap::Privacy]);
        // island off (a timer counting down alone): just its countdown capsule
        assert_eq!(kinds(&plan(Input { timer: true, ..Default::default() })), [Cap::Clock]);
    }

    #[test]
    fn gaps_are_real_and_hit_rects_match_the_drawing() {
        let caps = plan(Input { music: true, unread: true, quick: true, ..Default::default() });
        let lw = total(&caps);
        let rects: Vec<RECT> = (0..caps.len()).map(|i| rect(&caps, i, lw, COMPACT.1, 1.0)).collect();
        for pair in rects.windows(2) {
            assert!(pair[1].left - pair[0].right >= sc(6), "a real gap of nothing between capsules");
        }
        assert_eq!(rects[0].left, 0);
        assert_eq!(rects.last().unwrap().right, sc(lw as i32));
        // merged (split 0): the capsules tile the pill with no gap, for the morph
        let merged: Vec<RECT> = (0..caps.len()).map(|i| rect(&caps, i, lw, COMPACT.1, 0.0)).collect();
        for pair in merged.windows(2) {
            assert!((pair[1].left - pair[0].right).abs() <= 1);
        }
        // the quick buttons sit inside their capsule and apart from each other
        let btns = quick_buttons(&caps, lw, COMPACT.1, 1.0);
        assert_eq!(btns.len(), 3);
        let q = rects.last().unwrap();
        assert!(btns.iter().all(|(r, _)| r.left >= q.left && r.right <= q.right && r.top >= q.top && r.bottom <= q.bottom));
        for pair in btns.windows(2) {
            assert!(pair[0].0.right < pair[1].0.left);
        }
        // no quick capsule, no buttons to hit
        assert!(quick_buttons(&plan(Input::default()), lw, COMPACT.1, 1.0).is_empty());
    }

    #[test]
    fn morph_opens_gaps_monotonically_and_scales_with_the_window() {
        let caps = plan(Input { music: true, quick: true, ..Default::default() });
        let lw = total(&caps);
        let gap = |split: f32| rect(&caps, 1, lw, COMPACT.1, split).left - rect(&caps, 0, lw, COMPACT.1, split).right;
        assert!(gap(0.0).abs() <= 1 && gap(0.5) > gap(0.0) && gap(1.0) > gap(0.5));
        // spring overshoot past the target width: capsules stretch, gaps stay the split's
        let wide = rect(&caps, 2, lw * 1.2, COMPACT.1, 1.0);
        assert!(wide.right > sc(lw as i32));
        // hostile inputs stay finite and inside the window's left edge
        assert_eq!(rect(&caps, 99, lw, COMPACT.1, f32::NAN).right, 0);
        assert!(rect(&caps, 0, 0.0, COMPACT.1, 1.0).right >= 0);
    }

    #[test]
    fn stats_yield_the_battery_slot_but_keep_unread() {
        let i = Input { stats: true, battery: true, quick: true, ..Default::default() };
        assert_eq!(kinds(&plan(i)), [Cap::Clock, Cap::Stats, Cap::Quick]);
        let i = Input { stats: true, unread: true, battery: true, quick: true, ..Default::default() };
        assert_eq!(kinds(&plan(i)), [Cap::Clock, Cap::Stats, Cap::Unread, Cap::Quick]);
        assert!(total(&plan(i)) > total(&plan(Input { quick: true, ..Default::default() })));
        // a download gets its own capsule beside the clock, and its rect is findable for the click
        let caps = plan(Input { download: true, quick: true, ..Default::default() });
        assert_eq!(kinds(&caps), [Cap::Clock, Cap::Download, Cap::Quick]);
        assert!(rect_of(&caps, Cap::Download, total(&caps), COMPACT.1, 1.0).is_some_and(|r| r.right > r.left));
        assert!(rect_of(&caps, Cap::Music, total(&caps), COMPACT.1, 1.0).is_none());
    }
}
