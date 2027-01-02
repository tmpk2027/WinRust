//! rust-settings: the animations. Values move towards their targets once per painted frame; `paint` asks for the next one
//! while something still moves.

use super::*;
use std::{collections::HashMap, time::Instant};

#[derive(Default)]
pub(super) struct Fx {
    frame: Option<Instant>,
    /// When the view on screen appeared (None until its first paint, so a slow start does not eat the animation).
    shown: Option<Instant>,
    row: (Option<usize>, f32),
    row_out: (Option<usize>, f32), // the row the pointer just left, fading instead of vanishing
    back: f32,
    pub back_hover: bool,
    switches: HashMap<usize, f32>,
    scroll: f32,
    nav: Option<f32>, // the sidebar lens's y (logical px); None until its first paint
    jump: bool, // the next frame shows the scroll position at once, see `jump`
    wheel: f32, // the part of a wheel step smaller than a pixel
    rest: f32,  // the same for the open list and the sidebar
    previews: [f32; 14], // smooth preview floats (56 bytes, zero idle CPU when settled)
    preview_init: u16,
    moving: bool,
    dt: f32,
    still: bool, // Windows' "animation effects" are off
}

thread_local! { pub(super) static FX: RefCell<Fx> = RefCell::new(Fx::default()) }

pub(super) fn ease_out(t: f32) -> f32 { winrust_common::ui_anim::Bezier::SNAP.eval(t) }

/// `v` closer to `target`, by the same amount per second at any frame rate; snaps when close.
pub(super) fn approach(v: f32, target: f32, dt: f32, speed: f32) -> f32 {
    let step = (target - v) * (1.0 - (-speed * dt).exp());
    let n = v + step;
    // At large scroll offsets a subpixel step can round back to v and keep the timer running.
    if (target - n).abs() < 0.004 || (step != 0.0 && n == v) { target } else { n }
}

impl Fx {
    pub(super) fn begin(&mut self, refresh_hz: u32) {
        let now = Instant::now();
        self.dt = frame::step_dt(self.frame.map(|f| (now - f).as_secs_f32()), refresh_hz);
        self.frame = Some(now);
        self.moving = false;
        self.still = !winrust_common::motion::enabled();
        self.shown.get_or_insert(now);
    }
    /// Nothing moves any more: the next animation starts with one ordinary step.
    pub(super) fn idle(&mut self) {
        self.frame = None;
    }
    pub(super) fn moving(&self) -> bool {
        self.moving
    }
    fn step(&mut self, v: f32, target: f32, speed: f32) -> f32 {
        let n = if self.still { target } else { approach(v, target, self.dt, speed) };
        self.moving |= n != target;
        n
    }
    /// A new view appears.
    pub(super) fn enter(&mut self) {
        self.shown = None;
        self.row = (None, 0.0);
        self.row_out = (None, 0.0);
        self.switches.clear();
        (self.scroll, self.back_hover, self.preview_init) = (0.0, false, 0);
    }
    /// Smoothly animates a preview float (`0..14`); initializes to `target` on first frame and stops requesting frames once settled.
    pub(super) fn preview(&mut self, slot: usize, target: f32, speed: f32) -> f32 {
        if slot >= self.previews.len() { return target; }
        let bit = 1u16 << slot;
        let cur = if self.preview_init & bit == 0 { self.preview_init |= bit; target } else { self.previews[slot] };
        let next = self.step(cur, target, speed);
        self.previews[slot] = next;
        next
    }
    /// How far the view has come in, 0..1 (linear).
    pub(super) fn appear(&mut self) -> f32 {
        if self.still {
            return 1.0;
        }
        let t = self.shown.map_or(0.0, |s| s.elapsed().as_secs_f32() * 1000.0 / winrust_common::ui_anim::DUR_PANEL_MS);
        self.moving |= t < 1.0;
        t.clamp(0.0, 1.0)
    }
    pub(super) fn row_hover(&mut self, i: Option<usize>) -> f32 {
        if self.row.0 != i {
            // the row being left keeps its light and fades out (row_fading); coming straight
            // back to it resumes from that light instead of restarting from dark
            if self.row.0.is_some() && self.row.1 > 0.0 {
                self.row_out = self.row;
            }
            self.row = (i, if i.is_some() && i == self.row_out.0 { self.row_out.1 } else { 0.0 });
            if i.is_some() && i == self.row_out.0 {
                self.row_out = (None, 0.0);
            }
        }
        let speed = winrust_common::ui_anim::approach_speed(winrust_common::ui_anim::DUR_HOVER_MS);
        self.row.1 = self.step(self.row.1, i.is_some() as u8 as f32, speed);
        if self.row_out.0.is_some() {
            self.row_out.1 = self.step(self.row_out.1, 0.0, speed);
            if self.row_out.1 == 0.0 {
                self.row_out = (None, 0.0);
            }
        }
        self.row.1
    }
    /// The row still fading out after the pointer left it, and how lit it is. Read after
    /// `row_hover` in the same paint: that call is the one that steps both rows.
    pub(super) fn row_fading(&self) -> Option<(usize, f32)> {
        self.row_out.0.map(|i| (i, self.row_out.1))
    }
    pub(super) fn back(&mut self) -> f32 {
        self.back = self.step(self.back, self.back_hover as u8 as f32, winrust_common::ui_anim::approach_speed(winrust_common::ui_anim::DUR_HOVER_MS));
        self.back
    }
    /// Where the knob of switch `i` is, 0 (off) .. 1 (on).
    pub(super) fn knob(&mut self, i: usize, on: bool) -> f32 {
        let target = on as u8 as f32;
        let v = *self.switches.get(&i).unwrap_or(&target);
        let v = self.step(v, target, winrust_common::ui_anim::approach_speed(winrust_common::ui_anim::DUR_CLOSE_MS));
        self.switches.insert(i, v);
        v
    }
    /// The sidebar's chosen-row lens gliding to `target` (logical px): first paint and still
    /// (animations off) land at once, otherwise a spring-paced approach that keeps requesting
    /// frames until it settles. The position survives `enter`: resetting it there would make
    /// every page click jump, and the lens would never slide at all.
    pub(super) fn nav_y(&mut self, target: f32) -> f32 {
        let cur = self.nav.unwrap_or(target);
        let n = self.step(cur, target, winrust_common::ui_anim::SPRING_LENS.0.sqrt());
        self.nav = Some(n);
        n
    }
    pub(super) fn scroll(&mut self, target: i32) -> i32 {
        if std::mem::take(&mut self.jump) {
            self.scroll = target as f32;
        }
        self.scroll = self.step(self.scroll, target as f32, winrust_common::ui_anim::approach_speed(winrust_common::ui_anim::DUR_PANEL_MS));
        self.scroll.round() as i32
    }
    /// The rows follow a dragged scrollbar thumb at once instead of gliding after it.
    pub(super) fn jump(&mut self) {
        self.jump = true;
    }
    /// How far (logical px) a wheel step of `delta` scrolls; touchpads send many tiny ones, so fractions add up.
    pub(super) fn wheel(&mut self, delta: i16) -> i32 {
        self.wheel -= delta as f32 * 100.0 / 120.0;
        let by = self.wheel.trunc();
        self.wheel -= by;
        by as i32
    }
    /// The same for what moves by `per` a notch: the rows of the open list, the sidebar.
    pub(super) fn wheel_by(&mut self, delta: i16, per: i32) -> i32 {
        self.rest -= delta as f32 * per as f32 / 120.0;
        let by = self.rest.trunc();
        self.rest -= by;
        by as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_reach_their_target() {
        let mut v = 0.0;
        for _ in 0..200 {
            v = approach(v, 1.0, 0.008, 16.0);
        }
        assert_eq!(v, 1.0);
        assert!(ease_out(0.0) == 0.0 && ease_out(2.0) == 1.0);
    }

    #[test]
    fn first_frame_after_a_pause_uses_one_nominal_step() {
        let last = Instant::now() - std::time::Duration::from_millis(150);
        let mut fx = Fx { frame: Some(last), ..Fx::default() };
        fx.begin(60);
        assert_eq!(fx.dt, 1.0 / 60.0);
    }

    #[test]
    fn idle_forgets_the_last_frame_even_between_close_paints() {
        let mut fx = Fx::default();
        fx.begin(60);
        fx.idle();
        assert!(fx.frame.is_none());
        fx.begin(144);
        assert_eq!(fx.dt, 1.0 / 144.0);
    }

    #[test]
    fn a_touchpad_moves_the_open_list_by_whole_notches() {
        let mut fx = Fx::default();
        assert_eq!((0..8).map(|_| fx.wheel_by(-15, 1)).sum::<i32>(), 1);
        assert_eq!(fx.wheel_by(120, 1), -1);
        assert_eq!(fx.wheel_by(-120, 40), 40);
    }

    #[test]
    fn painting_never_waits_for_the_compositor() {
        assert!(!include_str!("draw/paint.rs").contains("DwmFlush"));
        assert!(!include_str!("draw/mod.rs").contains("DwmFlush"));
    }

    #[test]
    fn a_long_scroll_stops_requesting_frames() {
        let mut fx = Fx { dt: 0.016, ..Fx::default() };
        for _ in 0..200 {
            fx.moving = false;
            fx.scroll(80_000);
            if !fx.moving() {
                break;
            }
        }
        assert_eq!(fx.scroll, 80_000.0);
        assert!(!fx.moving());
    }

    #[test]
    fn a_row_the_pointer_left_fades_out_instead_of_vanishing() {
        let mut fx = Fx { dt: 0.016, ..Fx::default() };
        for _ in 0..200 { fx.moving = false; fx.row_hover(Some(1)); }
        assert_eq!(fx.row_hover(Some(1)), 1.0);
        fx.moving = false;
        assert_eq!(fx.row_hover(None), 0.0);
        let (row, k) = fx.row_fading().expect("the left row is still fading");
        assert_eq!(row, 1);
        assert!(k > 0.0 && k < 1.0 && fx.moving(), "fading, and asking for the next frame");
        // coming straight back resumes from the fading light, not from dark
        assert!(fx.row_hover(Some(1)) > k);
        assert!(fx.row_fading().is_none());
        for _ in 0..200 { fx.moving = false; fx.row_hover(None); }
        assert!(fx.row_fading().is_none() && !fx.moving(), "settled dark: no more frames");
        fx.still = true; // animations off: straight to the end state, nothing left fading
        fx.row_hover(Some(2));
        fx.row_hover(None);
        assert!(fx.row_fading().is_none());
    }

    #[test]
    fn the_nav_lens_glides_settles_and_still_jumps() {
        let mut fx = Fx { dt: 0.016, ..Fx::default() };
        assert_eq!(fx.nav_y(100.0), 100.0, "first paint lands, no slide from nowhere");
        let mid = fx.nav_y(300.0);
        assert!(mid > 100.0 && mid < 300.0 && fx.moving(), "gliding towards the row");
        for _ in 0..200 { fx.moving = false; fx.nav_y(300.0); }
        assert_eq!(fx.nav_y(300.0), 300.0);
        assert!(!fx.moving(), "settled: no more frames requested");
        fx.enter();
        assert!(fx.nav_y(500.0) < 500.0, "enter keeps the lens: a page click still slides");
        fx.still = true;
        assert_eq!(fx.nav_y(500.0), 500.0, "animations off: straight there");
    }

    #[test]
    fn the_wheel_glides_and_a_dragged_thumb_jumps() {
        let mut fx = Fx { dt: 0.008, ..Fx::default() };
        let first = fx.scroll(500);
        assert!(first > 0 && first < 500 && fx.moving());
        fx.moving = false;
        fx.jump();
        assert_eq!(fx.scroll(80_000), 80_000);
        assert!(!fx.moving());
        let next = fx.scroll(0); // the jump was for one frame: the next change glides again
        assert!(next > 0 && next < 80_000);
    }
}
