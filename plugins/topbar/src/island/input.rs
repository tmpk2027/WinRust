//! Island input that is not a plain click: scrubbing the track position and dragging a
//! fresh screenshot back out.

use super::*;

/// The wheel and middle click are the volume over the open island and over the compact
/// capsules at rest (before the dwell opens it); a card or an actionable push keeps them.
fn wheel_ok() -> bool {
    agent::lock().card.is_none()
        && ST.with_borrow(|s| (s.hover || s.pinned || (s.split > 0.5 && s.alpha > 0.0 && is_compact_h(s.h, compact_h()))) && s.hud.as_ref().is_none_or(|hud| hud.action.is_none()))
}

/// Handles the message when it is one of ours; None lets the window procedure carry on.
pub(super) unsafe fn handle(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    Some(match msg {
        WM_MOUSEMOVE if drag::active() => { drag::moved(); 0 }
        WM_MOUSEMOVE if drag::note_active() => 0, // a pressed push: the release tells click from swipe
        WM_LBUTTONDBLCLK => { drag::centre(); 0 }
        WM_MOUSEMOVE => {
            let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16 & 0xFFFF) as i16 as i32);
            if ST.with_borrow(|s| s.seek_drag) {
                if let Some((r, Btn::Seek)) = buttons(ST.with_borrow(|s| sc(s.w as i32)), ST.with_borrow(|s| sc(s.h as i32)), media().is_some(), ST.with_borrow(|s| s.timer_end != 0), DATE_W.get()).into_iter().find(|(_, b)| *b == Btn::Seek) {
                    crate::quick::seek(((x - r.left) as f32 / (r.right - r.left).max(1) as f32).clamp(0.0, 1.0));
                }
            } else if let Some((path, x0, y0)) = ST.with_borrow(|s| s.drag.clone()) {
                if (x - x0).abs() > sc(6) || (y - y0).abs() > sc(6) {
                    ST.with_borrow_mut(|s| { s.drag = None; s.hud = None; s.dirty = true; });
                    ReleaseCapture();
                    home::drag_out(h, &path); // blocks until the drop, like every OLE drag
                    SetTimer(h, TIMER, FRAME_MS, None);
                }
            }
            0
        }
        WM_LBUTTONUP if drag::active() => { drag::released(h); 0 }
        WM_LBUTTONUP if drag::note_active() => {
            let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16 & 0xFFFF) as i16 as i32);
            ReleaseCapture();
            match drag::note_release(x, y) {
                Some(drag::NoteAct::Open(n)) => drag::push_click(&n, false),
                Some(drag::NoteAct::Clear) => drag::push_click(&crate::notif::Note { id: 0, aumid: String::new(), app: String::new(), text: String::new(), sender: String::new(), reply: None }, true),
                Some(drag::NoteAct::Swipe(n)) => drag::swipe_away(&n),
                None => {}
            }
            SetTimer(HWND_ISL.load(Relaxed) as HWND, TIMER, FRAME_MS, None);
            0
        }
        WM_LBUTTONUP => {
            // released without dragging: a screenshot click annotates it in the editor
            let shot = ST.with_borrow_mut(|s| {
                s.seek_drag = false;
                let drag = s.drag.take();
                match (&drag, s.hud.as_ref().and_then(|hud| hud.action.clone())) {
                    (Some((path, _, _)), Some(HudAction::Shot(p))) if *path == p => { s.hud = None; s.dirty = true; Some(p) }
                    _ => None,
                }
            });
            ReleaseCapture();
            if let Some(path) = shot {
                crate::shot::open_editor(std::path::Path::new(&path));
            }
            0
        }
        WM_MOUSEWHEEL => {
            // the wheel over the island (open or compact capsules) is the volume, like on the bar
            if wheel_ok() {
                let steps = crate::bar_input::wheel_notches(i32::MAX - 1, wp);
                if steps != 0 {
                    add_volume(2 * steps);
                    ST.with_borrow_mut(|s| (s.wheel_until, s.moved, s.dirty) = (now() + 1500, now(), true));
                    SetTimer(HWND_ISL.load(Relaxed) as HWND, TIMER, FRAME_MS, None);
                }
            }
            0
        }
        WM_MBUTTONDOWN => {
            if wheel_ok() {
                toggle_mute();
                ST.with_borrow_mut(|s| (s.wheel_until, s.moved, s.dirty) = (now() + 1500, now(), true));
                SetTimer(HWND_ISL.load(Relaxed) as HWND, TIMER, FRAME_MS, None);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let host = HWND_ISL.load(Relaxed) as HWND;
            let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16 & 0xFFFF) as i16 as i32);
            let asking = agent::lock().card.is_some();
            // a shown change with an action takes the click before the buttons under it
            let action = ST.with_borrow(|s| if s.hover || s.pinned { None } else { s.hud.as_ref().and_then(|hud| hud.action.clone()) });
            match action {
                Some(HudAction::Code(code)) => {
                    crate::hist::set_text(h, &code);
                    ST.with_borrow_mut(|s| { s.flash_prio(G_KEYS, t!("Код скопирован", "Code copied", tw: "驗證碼已複製", zh: "验证码已复制", es: "Código copiado", uk: "Код скопійовано").to_string(), -1, 1800, Prio::Urgent); s.dirty = true; });
                    SetTimer(host, TIMER, FRAME_MS, None);
                    return Some(0);
                }
                Some(HudAction::Note(n)) => {
                    // press now, decide on release: a click opens, a sideways drag swipes it away
                    let clear = x >= ST.with_borrow(|s| sc(s.w as i32)) - sc((44.0 * alert_scale()) as i32); // the drawn clear segment, at the alert zoom
                    drag::note_begin(x, y, n, clear);
                    SetCapture(h);
                    return Some(0);
                }
                Some(HudAction::Shot(path)) => {
                    // press and move drags the file out; a plain click (released here) annotates.
                    // The click is told apart on the way up by whether the drag ever started.
                    ST.with_borrow_mut(|s| s.drag = Some((path, x, y)));
                    SetCapture(h);
                    return Some(0);
                }
                None => {}
            }
            // a download-capsule click at rest does its job and stays compact: the dwell must
            // not then open the panel under a pointer that only came to press it
            let at_rest = ST.with_borrow(|s| !s.hover && !s.pinned);
            if at_rest && ST.with_borrow(|s| s.split > 0.5) {
                // the download capsule locates the file in its folder and stays compact
                let (lw, lh, split, timer) = ST.with_borrow(|s| (s.w, s.h, s.split, s.timer_end != 0));
                let caps = capsule_plan(timer, media().is_some_and(|m| m.playing), covered());
                if let Some(r) = capsules::rect_of(&caps, capsules::Cap::Download, lw, lh, split) {
                    if hit(&r, x, y) {
                        if let Some(d) = home::download() {
                            winrust_common::reveal(&d.path);
                        }
                        ST.with_borrow_mut(|s| (s.block, s.dirty, s.moved) = (true, true, now()));
                        SetTimer(host, TIMER, FRAME_MS, None);
                        return Some(0);
                    }
                }
            }
            match wnd::button_at(x, y) {
                Some((_, b @ (Btn::Deny | Btn::Term | Btn::Allow))) => card::click(b),
                None if asking => {}
                Some((_, Btn::Prev)) => crate::quick::media(0),
                Some((_, Btn::Play)) => crate::quick::media(1),
                Some((_, Btn::Next)) => crate::quick::media(2),
                Some((r, Btn::Seek)) => {
                    crate::quick::seek(((x - r.left) as f32 / (r.right - r.left).max(1) as f32).clamp(0.0, 1.0));
                    ST.with_borrow_mut(|s| s.seek_drag = true); // and scrubbing by dragging along it
                    SetCapture(h);
                }
                Some((_, Btn::Note(id))) => {
                    // one notification line: open that notification's app/conversation
                    let note = crate::notif::LIST.lock().unwrap().iter().flatten().find(|n| n.id == id).cloned();
                    if let Some(n) = note {
                        crate::notif::mark_seen(id);
                        let opened = crate::notif::open_note(&n);
                        let ok = ST.with_borrow_mut(|s| {
                            let ok = drag::opened_note(s, &n, opened);
                            if ok && s.hud.as_ref().is_none_or(|hud| matches!(hud.action, Some(HudAction::Note(_)))) {
                                s.hud = None;
                            }
                            (s.hover, s.pinned, s.block, s.dirty) = (false, false, true, true);
                            ok
                        });
                        if ok {
                            crate::notif::dismiss(id);
                        } else {
                            ST.with_borrow_mut(drag::note_failed);
                        }
                    }
                }
                Some((_, Btn::Output)) => {
                    next_output();
                    if at_rest {
                        ST.with_borrow_mut(|s| s.block = true);
                    }
                }
                Some((_, Btn::Shot)) => {
                    // out of the picture first: the screen is copied as it is
                    ST.with_borrow_mut(|s| {
                        (s.hover, s.pinned, s.block, s.alpha, s.shown) = (false, false, true, 0.0, false);
                        s.hud = None;
                        s.out_until = now() + 500; // the next step would show it again before the copy
                    });
                    screens::hide(host);
                    SetTimer(host, SNIP_TIMER, 120, None);
                }
                Some((_, Btn::Timer)) => ST.with_borrow_mut(|s| {
                    let t = now();
                    s.timer_end = if s.timer_end == 0 { t + 300_000 } else { (s.timer_end + 300_000).min(t + 7_200_000) };
                    if at_rest {
                        s.block = true;
                    }
                }),
                Some((_, Btn::Date)) => {
                    // the island folds away, and the month opens under where it rests (the line or the clock pill)
                    ST.with_borrow_mut(|s| {
                        (s.hover, s.pinned, s.block) = (false, false, true);
                        s.hud = None;
                    });
                    let mut r: RECT = zeroed();
                    GetWindowRect(h, &mut r);
                    crate::fly::toggle_month((r.left + r.right) / 2, r.top + sc(month_gap()));
                }
                None => drag::begin(h), // drag sideways to move it; a plain click pins it on release
            }
            ST.with_borrow_mut(|s| (s.dirty, s.moved) = (true, now())); // a click is the pointer at work, like a move
            SetTimer(host, TIMER, FRAME_MS, None);
            0
        }
        _ => return None,
    })
}

/// The island's right-click menu (a native menu: arrows and Esc work, like every other menu here).
/// It only opens where the island already takes clicks: open, or showing a change with an action.
pub(super) unsafe fn menu(h: HWND, lp: LPARAM) {
    let m = CreatePopupMenu();
    if m.is_null() {
        return;
    }
    let pinned = ST.with_borrow(|s| s.pinned);
    let unread = home::unread() + ST.with_borrow(|s| s.note_queue.len());
    let reply_note = ST.with_borrow(|s| s.hud.as_ref().and_then(|h| h.action.clone())).and_then(|a| match a { HudAction::Note(n) if n.reply.is_some() => Some(n), _ => None });
    let rows: [(usize, &str, bool); 6] = [
        (1, if pinned { t!("Не удерживать открытым", "Let it close by itself", tw: "不再保持展開", zh: "不再保持展开", es: "Dejar que se cierre", uk: "Не тримати відкритим") } else { t!("Удерживать открытым", "Keep it open", tw: "保持展開", zh: "保持展开", es: "Mantener abierto", uk: "Тримати відкритим") }, true),
        (2, t!("Уведомления", "Notifications", tw: "通知", zh: "通知", es: "Notificaciones", uk: "Сповіщення"), true),
        (3, t!("Очистить все уведомления", "Clear all notifications", tw: "清除全部通知", zh: "清除全部通知", es: "Borrar todas las notificaciones", uk: "Очистити всі сповіщення"), unread > 0),
        (4, t!("Настройки острова", "Island settings", tw: "動態島設定", zh: "灵动岛设置", es: "Ajustes de la isla", uk: "Налаштування острова"), true),
        (6, t!("Ответить", "Reply", zh: "回复这条", tw: "回覆這條"), reply_note.is_some()),
        (5, t!("Скрыть сейчас", "Hide now", tw: "立即隱藏", zh: "立即隐藏", es: "Ocultar ahora", uk: "Сховати зараз"), true),
    ];
    for (id, label, enabled) in rows {
        AppendMenuW(m, if enabled { MF_STRING } else { MF_STRING | MF_GRAYED }, id, wide(label).as_ptr());
    }
    // engaged with the menu: the island stays up behind it instead of folding away mid-choice
    ST.with_borrow_mut(|s| (s.pinned, s.moved, s.dirty) = (true, now(), true));
    let mut pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: (lp >> 16 & 0xFFFF) as i16 as i32 };
    ClientToScreen(h, &mut pt);
    i18n::style::menus();
    let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, null());
    DestroyMenu(m);
    match cmd {
        1 => ST.with_borrow_mut(|s| (s.pinned, s.moved, s.dirty) = (!pinned, now(), true)),
        2 => {
            ST.with_borrow_mut(|s| {
                (s.hover, s.pinned, s.block) = (false, false, true);
                s.hud = None;
                s.dirty = true;
            });
            let mut r: RECT = zeroed();
            GetWindowRect(h, &mut r);
            crate::fly::toggle_month((r.left + r.right) / 2, r.top + sc(month_gap())); // the notifications live under the calendar
        }
        3 => {
            crate::notif::clear();
            ST.with_borrow_mut(|s| {
                s.note_queue.clear();
                s.flash_prio(G_BELL, t!("Все уведомления очищены", "All notifications cleared", tw: "通知已全部清除", zh: "通知已全部清除", es: "Avisos borrados", uk: "Сповіщення очищено").to_string(), -1, 1500, Prio::Note);
                s.dirty = true;
            });
        }
        4 => {
            ST.with_borrow_mut(|s| (s.hover, s.pinned, s.block, s.dirty) = (false, false, true, true));
            open_bar_settings();
        }
        6 => { if let Some(n) = reply_note { crate::notif::reply_ui::open(&n, Some(h as isize)); } }
        5 => ST.with_borrow_mut(|s| {
            (s.hover, s.pinned, s.block) = (false, false, true);
            s.hud = None;
            s.dirty = true;
        }),
        _ => ST.with_borrow_mut(|s| (s.pinned, s.moved, s.dirty) = (pinned, now(), true)), // Esc: as it was
    }
}

/// WM_NCHITTEST: the island is one drawn pill, so at rest its whole rect takes the
/// pointer, exactly as drawn. An open island, a card or an actionable change likewise.
pub(super) unsafe fn hit_test(h: HWND, lp: LPARAM) -> LRESULT {
    let open = ST.with_borrow(|s| s.hover || s.pinned || s.hud.as_ref().is_some_and(|hud| hud.action.is_some()));
    if open || agent::lock().card.is_some() {
        return HTCLIENT as LRESULT;
    }
    let mut r: RECT = zeroed();
    GetWindowRect(h, &mut r);
    let (x, y) = ((lp & 0xFFFF) as i16 as i32 - r.left, (lp >> 16 & 0xFFFF) as i16 as i32 - r.top);
    // the island is drawn as ONE pill (mask_shapes/glass_shapes), so the whole rect takes
    // the pointer (wheel volume, download click, right menu, drag to move): the section
    // gaps are painted glass, not holes, and must not let clicks fall through
    let split = ST.with_borrow(|s| s.split);
    if split > 0.5 && on() && !covered() {
        return HTCLIENT as LRESULT;
    }
    if wnd::button_at(x, y).is_some() { HTCLIENT as LRESULT } else { HTTRANSPARENT as LRESULT }
}
