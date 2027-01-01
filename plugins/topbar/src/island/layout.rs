//! topbar: Dynamic Island state queries, sizing, spring physics, and button layout.

use super::*;

impl State {
    pub(super) fn flash(&mut self, glyph: &'static str, text: String, level: i32, ms: u64) {
        self.flash_prio(glyph, text, level, ms, Prio::Low);
    }
    /// Shows a change unless a more important one is still up (see `Prio`): the volume readout must not
    /// cover a reminder or a verification code the user is reading.
    pub(super) fn flash_prio(&mut self, glyph: &'static str, text: String, level: i32, ms: u64, prio: Prio) -> bool {
        if self.hud.as_ref().is_some_and(|h| !h.expired(now()) && h.prio > prio) {
            return false;
        }
        self.hud = Some(Hud { glyph, text, level, until: now() + ms, paused: None, key: false, prio, action: None });
        self.dirty = true;
        true
    }
    /// The same, with something the user can do with it: copy a login code, drag a screenshot out.
    pub(super) fn flash_action(&mut self, glyph: &'static str, text: String, ms: u64, prio: Prio, action: HudAction) -> bool {
        if self.flash_prio(glyph, text, -1, ms, prio) {
            if let Some(hud) = &mut self.hud { hud.action = Some(action); }
            true
        } else { false }
    }
    /// The answer to a key the user just pressed (the volume, the brightness, a lock key). Unlike what happens by
    /// itself (a new track, the charger, a reminder) it is shown over a fullscreen app as well: see `stays_away`.
    pub(super) fn answer(&mut self, glyph: &'static str, text: String, level: i32, ms: u64) {
        if self.flash_prio(glyph, text, level, ms, Prio::Low) && let Some(hud) = &mut self.hud {
            hud.key = true;
        }
    }
}

/// The home panel (to-dos, notifications, calendar lines) in the open island.
pub(super) fn home_on() -> bool { crate::opt(Opt::IslandHomeOff) == 0 } pub(super) fn code_on() -> bool { crate::opt(Opt::IslandCodeOff) == 0 } // login codes: one click to copy
pub(super) fn on() -> bool {
    // the Smooth style is built around the centre pill: it is on there even without the island switch
    crate::opt_smooth(Opt::Island)
}
pub(super) fn notch() -> bool {
    crate::opt(Opt::IslandNotch) != 0
}
/// What is left at rest: 0 the line, 1 nothing, 2 a pill with the clock.
pub(super) fn rest_mode() -> u32 {
    crate::island_rest_value()
}
/// It shows changes by itself.
pub(crate) fn alerts_enabled(setting: u32, island: bool) -> bool {
    setting == 2 || (setting == 0 && island)
}

pub(crate) fn hud_on() -> bool {
    alerts_enabled(crate::opt(Opt::IslandQuiet), on())
}
/// The same, unless "Do not disturb" holds them back now.
pub(crate) fn alerting() -> bool {
    hud_on() && !crate::quiet::on()
}

pub(crate) const SIZES: [(u32, u32); 5] = [(1, 80), (0, 100), (2, 125), (3, 150), (4, 180)];

pub(super) fn alert_percent(setting: u32) -> u32 {
    SIZES.iter().find(|v| v.0 == setting).map_or(100, |v| v.1)
}

pub(super) fn alert_scale() -> f32 {
    alert_percent(crate::opt(Opt::IslandAlertSize)) as f32 / 100.0
}
/// Capsules and panel size on their own (LiquidNotch-style), ids ordered like SIZES; 0 is 100%, the old size.
pub(crate) const CAPSULE_SIZES: [(u32, u32); 8] = [(5, 50), (6, 70), (7, 80), (1, 95), (0, 100), (2, 115), (3, 130), (4, 150)]; pub(crate) const PANEL_SIZES: [(u32, u32); 8] = [(5, 50), (6, 70), (7, 80), (1, 85), (0, 100), (2, 115), (3, 130), (4, 150)];
fn form_scale(table: [(u32, u32); 8], o: Opt) -> f32 { table.iter().find(|v| v.0 == crate::opt(o)).map_or(100, |v| v.1) as f32 / 100.0 }
fn capsule_scale() -> f32 { form_scale(CAPSULE_SIZES, Opt::IslandCapsuleSize) } fn panel_scale() -> f32 { form_scale(PANEL_SIZES, Opt::IslandPanelSize) }
/// Folded height (notch included) / is-folded: fixed 40 px cut the 150% capsule out of clicks.
pub(super) fn compact_h() -> f32 { (COMPACT.1 * capsule_scale()).max(COMPACT.1) + if notch() { NOTCH_EXTRA } else { 0.0 } }
pub(super) fn is_compact_h(h: f32, c: f32) -> bool { h <= c + 6.0 } // 6 px spring-overshoot slack
/// Each form at its own scale; heights keep a floor, so below 100% mainly width shrinks.
pub(super) fn form_dims(s: Size, base: (f32, f32), capsule: f32, panel: f32) -> (f32, f32) { match s { Size::Compact => (base.0 * capsule, (base.1 * capsule).max(COMPACT.1)), Size::Expanded => (base.0 * panel, (base.1 * panel).max(92.0)), _ => base } }
pub(crate) unsafe fn preview_size(value: u32) {
    let sample = format!("{}%", alert_percent(value));
    ST.with_borrow_mut(|s| s.flash_prio(G_BELL, sample, -1, 1800, Prio::Note));
    update();
}

pub(super) fn alert_dims(zoom: f32, notched: bool) -> (f32, f32) {
    (HUD.0 * zoom, (HUD.1 + if notched { NOTCH_EXTRA } else { 0.0 }) * zoom)
}
pub(super) fn media() -> Option<crate::quick::Media> {
    crate::quick::MEDIA.lock().ok().and_then(|m| m.clone())
}
pub(super) fn now() -> u64 {
    unsafe { GetTickCount64() }
}

/// A fullscreen game, video or presentation, as Windows itself reports it (QUNS_BUSY / D3D fullscreen / presentation).
/// Not the bar's own rule: a maximized app must never hide the island.
/// Asked at most twice a second (it is not free, and every animation frame wants it).
unsafe fn fullscreen_app() -> bool {
    // the bar's own look at the window in front comes first: Windows' answer below needs Explorer's taskbar, which is
    // not there under WinRust (it then says nothing at all, and the island stood over videos and games)
    if FULLSCREEN.load(Relaxed) {
        return true;
    }
    thread_local! { static FS: Cell<(u64, bool)> = const { Cell::new((0, false)) }; }
    let (at, v) = FS.get();
    if now().saturating_sub(at) < 500 {
        return v;
    }
    let v = crate::quns_fullscreen();
    FS.set((now(), v));
    v
}

/// Who has the screen now. `everywhere`: the island was asked to stay over games and videos too (IslandFullscreen).
/// `exclusive` only tells a fullscreen app that owns the screen from one that does not: by itself it hides nothing.
pub(super) fn screen_of(everywhere: bool, full: bool, exclusive: bool) -> Screen {
    if everywhere || !full {
        Screen::Free
    } else if exclusive {
        Screen::Exclusive
    } else {
        Screen::Full
    }
}
/// Asked at most twice a second, like `fullscreen_app`.
unsafe fn exclusive_app() -> bool {
    thread_local! { static EX: Cell<(u64, bool)> = const { Cell::new((0, false)) }; }
    let (at, v) = EX.get();
    if at != 0 && now().saturating_sub(at) < 500 {
        return v;
    }
    let v = crate::exclusive_fullscreen();
    EX.set((now(), v));
    v
}
pub(super) unsafe fn screen() -> Screen {
    if crate::opt(Opt::IslandFullscreen) != 0 {
        return Screen::Free; // asked to stay over games and videos too
    }
    let full = fullscreen_app();
    screen_of(false, full, full && exclusive_app())
}

/// Does the island stay away now? Over a fullscreen app it does, but for the answer to a key the user just pressed
/// (`key`: the volume, the brightness, a lock key) and for the urgent few (`urgent`: a reminder, a finished timer,
/// a login code) — a video must not swallow those, and everything quieter waits. Over a game that owns the screen
/// nothing is shown, whatever it is: a window raised there throws the game out of full screen and minimizes it (#723).
pub(super) fn stays_away(screen: Screen, key: bool, urgent: bool) -> bool {
    match screen {
        Screen::Free => false,
        Screen::Full => !(key || urgent),
        Screen::Exclusive => true,
    }
}

/// Does the open island stay open? `over`: the pointer is on it; `quiet`: ms since the pointer last moved there, or
/// since it left; `pinned`: a click asked to keep it. Nothing keeps it open for good.
pub(super) fn stays_open(over: bool, quiet: u64, pinned: bool) -> bool {
    quiet < if pinned { PIN_MS } else if over { IDLE_MS } else { GRACE_MS }
}

/// Which size the island wants now. Pure, so the rules have tests. `open`: the pointer opened it or a click keeps it
/// open; `hud`: it has a change to show; `rest`: the setting (rest_mode); `covered`: a maximized window is under it.
pub(super) fn target(open: bool, hud: bool, rest: u32, timer: bool, covered: bool, stats: bool) -> Size {
    if open {
        Size::Expanded
    } else if hud {
        Size::Hud
    } else if timer {
        Size::Compact // its countdown: the user asked for it
    } else if stats && !covered {
        Size::Compact // the stats live in the clock pill, whatever is left at rest
    } else {
        match rest {
            1 => Size::Hidden,
            2 if !covered => Size::Compact,
            _ => Size::Nub, // also the clock pill over a maximized window: it would sit on the title bar or the tabs
        }
    }
}

/// The capsule plan for what is true right now: the one place the pure layout
/// (capsules.rs) meets the live readings. Over a maximized window's title bar, or
/// with the island off, only the countdown the user asked for may stand there.
pub(super) unsafe fn capsule_plan(timer: bool, music: bool, covered: bool) -> Vec<capsules::Capsule> {
    if covered || !on() {
        return capsules::plan(capsules::Input { timer, ..Default::default() });
    }
    let privacy = home_on() && { let (mic, cam) = home::privacy(); mic || cam };
    capsules::plan(capsules::Input { timer, music, stats: stats(), download: home_on() && home::download().is_some(), privacy, unread: home::unread() > 0, battery: BAT.get().0 >= 0 })
}

/// A notification push is wider than a volume readout, like a phone banner. The compact
/// island is as wide as its Smooth capsules plus their gaps (capsules.rs).
pub(super) fn dims_note(s: Size, caps: &[capsules::Capsule], has_media: bool, note: bool) -> (f32, f32) {
    let (w, h) = match s {
        Size::Hidden => (NUB.0, 2.0),
        Size::Nub => NUB,
        Size::Compact => (capsules::total(caps), COMPACT.1),
        Size::Hud if note => return (352.0 * alert_scale(), (HUD.1 + if notch() { NOTCH_EXTRA } else { 0.0 }) * alert_scale()),
        Size::Hud => return alert_dims(alert_scale(), notch()),
        Size::Expanded if has_media && home_on() => EXPANDED,
        Size::Expanded if has_media => (320.0, 112.0),
        Size::Expanded if home_on() => EXPANDED_IDLE,
        Size::Expanded => (304.0, 88.0),
        Size::Agent => COMPACT_AGENT,
        Size::Card => card::SIZE,
    };
    // the notch's extra height is for what it shows; the line at rest stays as thin as it is
    let (w, h) = form_dims(s, (w, h), capsule_scale(), panel_scale()); (w, h + if notch() && !matches!(s, Size::Hidden | Size::Nub) { NOTCH_EXTRA } else { 0.0 })
}

/// One step of a critically-damped-ish spring toward `to` (Apple's island overshoots a touch: so does this).
pub(super) fn spring(mut x: f32, mut v: f32, to: f32, dt: f32) -> (f32, f32) {
    const K: f32 = winrust_common::ui_anim::SPRING_ISLAND.0; // stiffness: open / close in about a quarter second
    const D: f32 = winrust_common::ui_anim::SPRING_ISLAND.1; // damping: near-critical (ratio ~0.95), a hint of overshoot and no bounce
    // small fixed sub-steps: a late frame (50 ms) must not make the spring blow up
    let n = (dt / 0.004).ceil().max(1.0) as u32;
    let h = dt / n as f32;
    for _ in 0..n {
        v += (K * (to - x) - D * v) * h;
        x += v * h;
    }
    (x, v)
}

/// The window's top-left y in screen px: under a bar at the top, else at the screen edge (a notch touches it).
pub(super) unsafe fn top_y() -> i32 {
    edge_y() + if notch() { 0 } else { sc(TOP_GAP as i32) }
}

/// The y the island's zone starts at: the screen's top edge, or the lower edge of a bar that is there.
pub(super) unsafe fn edge_y() -> i32 {
    // a bar floated against the top pushes the island under it, like a bar snapped there
    if crate::dragbar::free_pos().is_some() && !vert() && bar_top() <= crate::barmon::top() + bar_h() {
        return bar_top() + bar_h();
    }
    crate::barmon::top() + if at_top() { bar_h() } else { 0 }
}

/// The open island's buttons, in window px. With a player: its position line and previous, play / pause, next at the
/// left of the bottom row. Always: the next sound output, a screenshot and the timer (wider while it runs: it
/// shows the time left) at the right, in the bottom row with a player and beside the clock without one. Without a player
/// the date line under the clock (`date_w` px wide, 0 when it is not drawn) opens the month; it stops short of the battery.
pub(super) fn buttons(w: i32, h: i32, has_media: bool, timer: bool, date_w: i32) -> Vec<(RECT, Btn)> {
    let mut v = Vec::with_capacity(7);
    if !has_media && date_w > 0 {
        let cy = h - sc(19);
        v.push((RECT { left: sc(9), top: cy - sc(12), right: (sc(25) + date_w).min(w - sc(104)), bottom: cy + sc(12) }, Btn::Date));
    }
    let cy = if has_media { h - sc(22) } else { sc(25) }; // with a player the bottom row; without, beside the clock
    let sq = |x: i32, d: i32| RECT { left: x, top: cy - d / 2, right: x + d, bottom: cy - d / 2 + d };
    if has_media {
        v.push((RECT { left: sc(14), top: h - sc(53), right: w - sc(14), bottom: h - sc(39) }, Btn::Seek));
        v.push((sq(sc(14), sc(26)), Btn::Prev));
        v.push((sq(sc(46), sc(30)), Btn::Play));
        v.push((sq(sc(82), sc(26)), Btn::Next));
    }
    let tw = sc(if timer { 54 } else { 26 });
    let mut x = w - sc(14) - tw;
    v.push((RECT { left: x, top: cy - sc(13), right: x + tw, bottom: cy - sc(13) + sc(26) }, Btn::Timer));
    for b in [Btn::Shot, Btn::Output] {
        x -= sc(32);
        v.push((sq(x, sc(26)), b));
    }
    v
}

/// The rect of home-panel line `i` in the open island, window px: drawing and hit-testing share it.
pub(super) fn home_line_rect(w: i32, has_media: bool, i: usize) -> RECT {
    let top_pad = if notch() { sc(NOTCH_EXTRA as i32) } else { 0 };
    let top = top_pad + sc(if has_media { 56 } else { 50 }) + sc(20) * i as i32;
    RECT { left: sc(12), top, right: w - sc(12), bottom: top + sc(18) }
}

/// How far below the island's top the month from its date starts, logical px: clear of the clock pill at rest.
pub(super) fn month_gap() -> i32 {
    ((COMPACT.1 * capsule_scale()).max(COMPACT.1) + if notch() { NOTCH_EXTRA } else { 0.0 }) as i32 + 10
}

/// The open island is tall enough for its buttons (they appear once it has grown).
pub(super) fn has_controls(h: i32) -> bool {
    h > sc(68)
}

pub(super) fn hit(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub(super) fn mmss(ms: i64) -> String {
    let s = (ms / 1000).max(0);
    format!("{}:{:02}", s / 60, s % 60)
}

/// Where the track is now: a playing one has moved on since its position was read.
pub(super) fn pos_now(m: &crate::quick::Media) -> i64 {
    let on = if m.playing { crate::quick::wall_ms().saturating_sub(m.at) as i64 } else { 0 };
    (m.pos + on).clamp(0, m.len.max(0))
}
