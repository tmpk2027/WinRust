//! topbar: Dynamic Island watch/step animation loop.

use super::*;

/// Looks for what the island shows by itself: the volume, the sound output, the charger, the brightness, the timer.
/// Cheap (no drawing, nothing asked of another process but the screen's brightness twice a second), called about
/// ten times a second.
pub(super) unsafe fn watch(t: u64) {
    agent_jump_key();
    let rang = ST.with_borrow_mut(|s| {
        let rang = s.timer_end != 0 && t >= s.timer_end;
        if rang {
            s.timer_end = 0;
            s.flash_prio(G_TIMER, t!("Таймер закончился", "Timer finished", tw: "計時器時間到", zh: "计时结束", es: "Temporizador terminado", uk: "Таймер завершився", fr: "Minuteur terminé", de: "Timer abgelaufen", tr: "Zamanlayıcı bitti").to_string(), -1, 6000, Prio::Urgent);
        }
        rang
    });
    if rang {
        windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(0x40);
    }
    if !alerting() {
        // what changes meanwhile is no news once they are on again
        ST.with_borrow_mut(|s| {
            (s.vol, s.ac, s.bright) = (None, None, None);
            s.out.clear();
        });
        return;
    }
    // The bar reads the volume once a second and whenever it changes it itself: that copy costs nothing. Asking the
    // sound device takes 5 ms, so it is asked only in the half second after a volume key, when the answer is news.
    // microphone / camera in use (Windows' ConsentStore, local only): say so once when it starts
    if home_on() && crate::display_on() { // display off: the notice would be unseen and the transition spent
        let now_priv = home::privacy();
        let was = ST.with_borrow_mut(|s| std::mem::replace(&mut s.priv_seen, now_priv));
        if now_priv != was && (now_priv.0 || now_priv.1) && !ST.with_borrow(|s| s.hover || s.pinned) {
            let msg = match now_priv {
                (true, true) => t!("Микрофон и камера используются", "Microphone and camera in use", tw: "麥克風與攝影機使用中", zh: "麦克风与摄像头使用中", es: "Micrófono y cámara en uso", uk: "Мікрофон і камера використовуються"),
                (true, false) => t!("Микрофон используется", "Microphone in use", tw: "麥克風使用中", zh: "麦克风使用中", es: "Micrófono en uso", uk: "Мікрофон використовується"),
                _ => t!("Камера используется", "Camera in use", tw: "攝影機使用中", zh: "摄像头使用中", es: "Cámara en uso", uk: "Камера використовується"),
            };
            ST.with_borrow_mut(|s| { s.flash_prio("\u{E720}", msg.to_string(), -1, 3500, Prio::Note); });
        }
    }
    if ST.with_borrow(|s| t < s.burst) {
        read_volume();
    }
    let vol = Some(VOL.get()).filter(|v| v.0 >= 0);
    let name = OUTPUT_NAME.with_borrow(Clone::clone);
    let (pct, ac) = BAT.get();
    let bright = (crate::display_on() && ST.with_borrow(|s| t.saturating_sub(s.last_bright) >= 500)).then(crate::fly::brightness_fast);
    ST.with_borrow_mut(|s| {
        let open = s.hover || s.pinned; // an open island shows these in its own buttons
        if let Some(v) = vol {
            if s.out != name {
                if !s.out.is_empty() && !name.is_empty() && !open {
                    s.flash(G_OUTPUT, name.clone(), -1, 2400);
                }
                s.out = name;
            } else if s.vol.is_some_and(|old| old != v) && !open {
                if v.1 {
                    s.answer(G_MUTE, t!("Без звука", "Muted", tw: "已靜音", zh: "已静音", es: "Silenciado", uk: "Без звуку", fr: "Son coupé", de: "Stumm", tr: "Ses kapalı").to_string(), -1, 1600);
                } else {
                    s.answer(vol_glyph(v.0), String::new(), v.0, 1600);
                }
            }
            s.vol = Some(v);
        }
        let plugged = pct >= 0 && s.ac.is_some_and(|a| a != ac);
        if plugged && !open {
            let what = if ac { t!("Заряжается", "Charging", tw: "充電中", zh: "正在充电", es: "Cargando", uk: "Заряджається", fr: "En charge", de: "Wird geladen", tr: "Şarj oluyor") } else { t!("От батареи", "On battery", tw: "使用電池", zh: "使用电池", es: "Con batería", uk: "Від батареї", fr: "Sur batterie", de: "Akkubetrieb", tr: "Pilde") };
            s.flash(if ac { "\u{E83E}" } else { "\u{E83F}" }, format!("{what} {pct}%"), -1, 2400);
        }
        if pct >= 0 {
            s.ac = Some(ac);
        }
        if let Some(b) = bright {
            s.last_bright = t;
            match b {
                // the panel has one brightness on the charger and one on the battery: plugging in is not a change of it
                Some(b) => {
                    if s.bright.is_some_and(|old| old != b) && !open && !plugged {
                        s.answer(G_SUN, String::new(), b, 1600);
                    }
                    s.bright = Some(b);
                }
                None => {
                    // no such panel, or its lid is closed: ask again in half a minute
                    s.bright = None;
                    s.last_bright = t + 30_000;
                }
            }
        }
    });
}

/// One frame: the spring, the fade, the window's place, the drawing; returns whether anything still moves.
pub(super) unsafe fn step(screen: Screen) -> bool {
    let m = media();
    let playing = m.as_ref().is_some_and(|m| m.playing);
    let t = now();
    if ST.with_borrow(|s| t < s.out_until) {
        return true; // a screenshot is being taken
    }
    let cov = covered();
    let show = alerting();
    let (hwnd, moving, draw, alert, clickable) = ST.with_borrow_mut(|s| {
        // a new track is named for a moment
        let title = m.as_ref().map(|m| m.title.clone()).unwrap_or_default();
        if !title.is_empty() && title != s.track && !s.track.is_empty() && show && !(s.hover || s.pinned) {
            s.flash(G_NOTE, title.clone(), -1, 2600);
        }
        s.track = title;
        if s.hud.as_ref().is_some_and(|h| h.expired(t)) {
            s.hud = None;
            s.dirty = true;
            feed::next_note(s); // the next push takes its 3 s turn, then folds away
        }
        let timer = s.timer_end != 0;
        let mut size = if on() {
            target(s.hover || s.pinned, s.hud.is_some(), rest_mode(), timer, cov, stats())
        } else if s.hud.is_some() {
            Size::Hud
        } else if timer {
            Size::Compact // a timer set from Start counts down even with the island switched off
        } else {
            Size::Hidden
        };
        let bubble = agent::bubble(t);
        let needs_me = bubble.as_ref().is_some_and(|b| b.phase.needs_me());
        let asking = agent::lock().card.is_some();
        if asking {
            size = Size::Card; // it asks: over everything
        } else if needs_me && on() && !cov && s.hud.is_none() && !s.hover && !(s.pinned && !WE_PINNED.get()) {
            // waiting / done / failed: the bubble stays up and takes the click (pinned, so clicks do not fall
            // through it; unpinned again below when the phase ends, if the pin was ours)
            size = Size::Agent;
            if screen == Screen::Free && !s.pinned {
                s.pinned = true;
                WE_PINNED.set(true);
            }
        } else if matches!(size, Size::Nub | Size::Compact | Size::Hidden) && on() && !timer && !cov && bubble.is_some() {
            size = Size::Agent; // working: the spinner pill in the clock's place
        }
        if WE_PINNED.get() && !(needs_me && !asking && on() && !cov && screen == Screen::Free && s.hud.is_none()) {
            s.pinned = false; // the phase ended, or the bubble may not stand here: our pin goes back
            WE_PINNED.set(false);
        }
        let wide = playing;
        let note_wide = matches!(s.hud.as_ref().and_then(|h| h.action.as_ref()), Some(HudAction::Note(_)));
        // the Smooth capsules for this moment (clock/timer, music, status, quick buttons):
        // their total is the compact width, and opening springs their gaps shut
        let caps = capsule_plan(timer, playing, cov);
        let (tw, th) = dims_note(size, &caps, m.is_some(), note_wide);
        let tw = if size == Size::Agent && needs_me { 380.0 } else { tw };
        let tsplit = if size == Size::Compact { 1.0 } else { 0.0 };
        // real elapsed time: a late WM_TIMER must not slow the animation down (clamped after a rest)
        // Instant, not the tick count: that one only moves every 16 ms, and frames come closer than that
        let at = std::time::Instant::now();
        let dt = s.last_frame.replace(at).map_or(0.016, |last| (at - last).as_secs_f32().clamp(0.001, 0.05)) * speed();
        let animate = winrust_common::motion::enabled();
        let ta = match size {
            _ if stays_away(screen, s.hud.as_ref().is_some_and(|h| h.key), s.hud.as_ref().is_some_and(|h| h.prio == Prio::Urgent)) => 0.0,
            Size::Hidden => 0.0,
            Size::Nub => NUB_ALPHA,
            _ => 1.0,
        };
        if animate {
            (s.w, s.vw) = spring(s.w, s.vw, tw, dt);
            (s.h, s.vh) = spring(s.h, s.vh, th, dt);
            (s.split, s.vsplit) = spring(s.split, s.vsplit, tsplit, dt);
            s.alpha += (ta - s.alpha) * (1.0 - 0.7f32.powf(dt / speed() / 0.016)); // 0.3 per 16 ms, at any frame rate
            if (s.alpha - ta).abs() < 0.01 {
                s.alpha = ta;
            }
            if playing || bubble.as_ref().is_some_and(|b| b.phase == agent::Phase::Working) {
                s.phase += dt; // the equalizer's clock is the spinner's too
            }
        } else {
            // with Windows' animation effects off it is there at its new size and opacity at once
            (s.w, s.h, s.vw, s.vh, s.split, s.vsplit) = (tw, th, 0.0, 0.0, tsplit, 0.0);
            s.alpha = ta;
        }
        let settled = (s.w - tw).abs() < 0.3 && (s.h - th).abs() < 0.3 && s.vw.abs() < 1.0 && s.vh.abs() < 1.0 && (s.split - tsplit).abs() < 0.01 && s.vsplit.abs() < 0.05 && s.alpha == ta;
        if settled {
            (s.w, s.h, s.vw, s.vh, s.split, s.vsplit) = (tw, th, 0.0, 0.0, tsplit, 0.0);
        }
        // the equalizer moves in the clock pill while music plays; an open island is drawn while the pointer is on it anyway
        let spinning = animate && size == Size::Agent && bubble.as_ref().is_some_and(|b| b.phase == agent::Phase::Working);
        let animating = !settled || spinning || (animate && wide && size == Size::Compact && s.alpha > 0.0);
        // at rest the clock and the countdown are drawn once a second; the line never changes (drawn again now and
        // then all the same: the colours or the screen's scale may have)
        // Only the Colour-glow rim moves on a settled island, so only it earns the ~30 fps
        // redraw; in every other style the settled picture is still and a full layered
        // render ten times a second (the rest tick) is kernel/DWM idle spin. The
        // equalizer/spinner set `animating` and still draw every tick. Display off:
        // nothing is drawn at all (dirty/last_draw keep, so wake redraws at once).
        let every = if matches!(size, Size::Nub | Size::Hidden) { 10_000 } else if animate && glow_style() { 33 } else { 1000 };
        let draw = crate::display_on() && (animating || s.dirty || s.hover || size == Size::Card || t.saturating_sub(s.last_draw) >= every);
        if draw {
            s.last_draw = t;
            s.dirty = false;
        }
        (s.hwnd, animating, draw, size == Size::Hud, size == Size::Agent && needs_me && screen == Screen::Free)
    });
    if clickable {
        // the pin alone is not enough: the window proc re-derives click-through from its own open state each
        // tick (and a pin with the pointer long gone expires there), so say it plainly here, after it ran
        wnd::set_through(hwnd, false);
    }
    let alpha = ST.with_borrow(|s| s.alpha);
    if alpha <= 0.0 {
        if ST.with_borrow(|s| s.shown) {
            screens::hide(hwnd);
            ST.with_borrow_mut(|s| s.shown = false);
        }
        return moving;
    }
    if draw {
        render(hwnd, m.as_ref(), alert);
    }
    moving
}

/// Today's next reminder, as "18:00 call mum".
pub(super) fn next_reminder() -> Option<String> {
    let n = crate::rem::now();
    crate::rem::on_day((n.0, n.1, n.2)).into_iter().filter(|r| r.at > n).min_by_key(|r| r.at).map(|r| format!("{:02}:{:02} {}", r.at.3, r.at.4, r.text))
}

thread_local! {
    /// The pin is ours (a needs-me bubble), not the user's click: take it back when the phase ends.
    static WE_PINNED: Cell<bool> = const { Cell::new(false) };
    static JUMP_WAS_DOWN: Cell<bool> = const { Cell::new(false) };
}

/// The optional "jump to the agent that needs me" shortcut (`BarAgentJump`, unbound by default, so it cannot
/// conflict with anything until the user picks a combination in the shortcut registry). Polled here, on the
/// island's watch tick, instead of the keyboard hook (run/): the key is not eaten, so pick a combination no
/// other program uses — the registry's own conflict check covers WinRust's shortcuts.
fn agent_jump_key() {
    use winrust_common::shortcuts::{self, Action, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};
    let sc = shortcuts::get(Action::BarAgentJump);
    if sc.is_none() {
        JUMP_WAS_DOWN.set(false);
        return;
    }
    let down = |vk: u16| unsafe { GetAsyncKeyState(vk as i32) } < 0;
    let mods = (if down(VK_MENU) { MOD_ALT } else { 0 })
        | (if down(VK_CONTROL) { MOD_CONTROL } else { 0 })
        | (if down(VK_SHIFT) { MOD_SHIFT } else { 0 })
        | (if down(VK_LWIN) || down(VK_RWIN) { MOD_WIN } else { 0 });
    let pressed = sc.matches(mods, sc.vk) && down(sc.vk as u16);
    if pressed && !JUMP_WAS_DOWN.replace(true) {
        card::jump();
    } else if !pressed {
        JUMP_WAS_DOWN.set(false);
    }
}
