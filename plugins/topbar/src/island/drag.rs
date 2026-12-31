//! Dragging the island sideways: it stays where it was dropped (screens::offset), a plain
//! click still pins it, and a double click puts it back in the centre.
use super::*;

thread_local! {
    /// A drag in progress: (pointer x at press, offset then, moved past the click threshold).
    static DRAG: Cell<Option<(i32, i32, bool)>> = const { Cell::new(None) };
}

pub(super) unsafe fn begin(h: HWND) {
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    DRAG.set(Some((pt.x, screens::offset(), false)));
    SetCapture(h);
}

pub(super) unsafe fn active() -> bool {
    DRAG.get().is_some()
}

pub(super) unsafe fn moved() {
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    if let Some((x0, off0, _)) = DRAG.get() {
        if (pt.x - x0).abs() >= sc(4) {
            DRAG.set(Some((x0, off0, true)));
            screens::set_offset(off0 + pt.x - x0, false);
            ST.with_borrow_mut(|s| s.dirty = true);
        }
    }
    wake_timer();
}

pub(super) unsafe fn released(h: HWND) {
    if GetCapture() == h {
        ReleaseCapture();
    }
    if let Some((_, _, moved)) = DRAG.take() {
        if moved {
            screens::set_offset(screens::offset(), true);
        } else {
            ST.with_borrow_mut(|s| s.pinned = !s.pinned);
        }
    }
    ST.with_borrow_mut(|s| (s.dirty, s.moved) = (true, now()));
    wake_timer();
}

pub(super) unsafe fn centre() {
    screens::set_offset(0, true);
    ST.with_borrow_mut(|s| s.dirty = true);
    wake_timer();
}

unsafe fn wake_timer() {
    SetTimer(HWND_ISL.load(Relaxed) as HWND, TIMER, FRAME_MS, None);
}

/// What releasing a pressed notification push means.
pub(super) enum NoteAct {
    Open(crate::notif::Note),
    Clear,
    Swipe(crate::notif::Note),
}

thread_local! {
    /// A push being pressed: (x, y at press, the note, press began on the clear segment).
    static NOTE: RefCell<Option<(i32, i32, crate::notif::Note, bool)>> = const { RefCell::new(None) };
}

pub(super) fn note_begin(x: i32, y: i32, n: crate::notif::Note, clear: bool) {
    NOTE.with_borrow_mut(|v| *v = Some((x, y, n, clear)));
}

pub(super) fn note_active() -> bool {
    NOTE.with_borrow(|v| v.is_some())
}

/// A sideways drag past `at` px, clearly more sideways than vertical: a swipe, not a click.
fn swipe_close(dx: i32, dy: i32, at: i32) -> bool {
    dx.abs() >= at && dx.abs() >= dy.abs() * 2
}

pub(super) fn note_release(x: i32, y: i32) -> Option<NoteAct> {
    let (x0, y0, n, clear) = NOTE.with_borrow_mut(|v| v.take())?;
    Some(if swipe_close(x - x0, y - y0, sc(48)) {
        NoteAct::Swipe(n)
    } else if clear {
        NoteAct::Clear
    } else {
        NoteAct::Open(n)
    })
}

/// A WeChat/QQ click that only reached the app says so, instead of pretending the
/// conversation was found. Returns whether the notification was opened at all.
pub(super) fn opened_note(s: &mut State, n: &crate::notif::Note, opened: crate::notif::Opened) -> bool {
    use crate::notif::Opened;
    match opened {
        Opened::Located => true,
        Opened::App if crate::notif::chat_app(n) => {
            s.flash_prio(G_BELL, t!("Открыто приложение, диалог не найден", "App opened; conversation not located", tw: "已開啟應用，未能定位到會話", zh: "已打开应用，未能定位到会话", es: "App abierta; conversación no localizada", uk: "Програму відкрито, діалог не знайдено").to_string(), -1, 2500, Prio::Note);
            true
        }
        Opened::App => true,
        Opened::Failed => false,
    }
}

pub(super) fn note_failed(s: &mut State) {
    s.flash_prio(G_BELL, t!("Не удалось открыть приложение, уведомление сохранено", "Could not open the app; notification kept", tw: "打不開對應應用，通知已保留", zh: "打不开对应应用，通知已保留", es: "No se pudo abrir la app; aviso guardado", uk: "Не вдалося відкрити програму; сповіщення збережено").to_string(), -1, 2500, Prio::Note);
    s.dirty = true;
}

/// A push clicked (not swiped): the clear segment clears all, the body opens the app or
/// conversation; failure keeps the notification and says so instead of dropping it.
pub(super) fn push_click(n: &crate::notif::Note, clear: bool) {
    if clear {
        crate::notif::clear();
        ST.with_borrow_mut(|s| {
            s.note_queue.clear();
            s.flash_prio(G_BELL, t!("Все уведомления очищены", "All notifications cleared", tw: "通知已全部清除", zh: "通知已全部清除", es: "Avisos borrados", uk: "Сповіщення очищено").to_string(), -1, 1500, Prio::Note);
            s.dirty = true;
        });
        return;
    }
    let opened = crate::notif::open_note(n);
    let ok = ST.with_borrow_mut(|s| {
        let ok = opened_note(s, n, opened);
        if ok && s.hud.as_ref().is_some_and(|hud| matches!(&hud.action, Some(HudAction::Note(m)) if m.id == n.id)) {
            s.hud = None; // opened: the push folds, the next takes its turn
            feed::next_note(s);
        }
        s.dirty = true;
        ok
    });
    if ok {
        if n.id != 0 {
            crate::notif::dismiss(n.id);
        }
    } else {
        ST.with_borrow_mut(note_failed);
    }
}


/// Swiped away: only this notification goes, the next push takes its turn.
pub(super) fn swipe_away(n: &crate::notif::Note) {
    if n.id != 0 {
        crate::notif::dismiss(n.id);
    }
    ST.with_borrow_mut(|s| {
        s.note_queue.retain(|q| q.id != n.id);
        if s.hud.as_ref().is_some_and(|hud| matches!(&hud.action, Some(HudAction::Note(m)) if m.id == n.id)) {
            s.hud = None;
            feed::next_note(s);
        }
        s.dirty = true;
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_swipe_is_sideways_and_long_enough() {
        assert!(super::swipe_close(60, 10, 48));
        assert!(super::swipe_close(-60, -20, 48));
        assert!(!super::swipe_close(30, 0, 48)); // a click that wandered
        assert!(!super::swipe_close(60, 40, 48)); // mostly vertical: not a swipe
    }
}
