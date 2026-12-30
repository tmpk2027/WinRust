//! The media card's progress waveform, shared by the quick panel and its macOS face
//! (shares the flyout items through `super::*`).

use super::*;

/// The media card's progress waveform: bars lit up to the real played fraction in pastel
/// iridescence, the rest dim; while playing they breathe (and keep the panel repainting),
/// paused they sit low and still. No track length, no bars: nothing fake is drawn.
pub(super) unsafe fn media_wave(dc: HDC, rc: RECT, m: &crate::quick::Media) {
    if m.len <= 0 || rc.right - rc.left < sc(40) {
        return;
    }
    let on = if m.playing { crate::quick::wall_ms().saturating_sub(m.at) as i64 } else { 0 };
    let frac = ((m.pos + on).clamp(0, m.len) as f32 / m.len as f32).clamp(0.0, 1.0);
    let playing = m.playing && winrust_common::motion::enabled();
    if playing {
        BUSY.set(true);
    }
    let phase = (now_ms() % 2400) as f32 / 2400.0;
    let n = ((rc.right - rc.left) / sc(7)).clamp(8, 32) as usize;
    let mid = (rc.top + rc.bottom) / 2;
    for i in 0..n {
        let x = rc.left + (rc.right - rc.left) * i as i32 / n as i32;
        let h = ((rc.bottom - rc.top) as f32 * winrust_common::ui_anim::wave_height(i, phase, playing)) as i32;
        let lit = (i as f32 + 0.5) / n as f32 <= frac;
        let (pr, pg, pb) = winrust_common::ui_anim::pastel_glass(i as f32 / n as f32);
        let col = if lit { rgb(pr, pg, pb) } else { mix(card(), pal().text, 0.18) };
        unsafe { fill(dc, RECT { left: x, top: mid - h / 2, right: x + sc(3), bottom: mid + h / 2 }, col, sc(3)) };
    }
}

