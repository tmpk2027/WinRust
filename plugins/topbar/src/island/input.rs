//! Island input that is not a plain click: scrubbing the track position and dragging a
//! fresh screenshot back out.

use super::*;

/// Handles the message when it is one of ours; None lets the window procedure carry on.
pub(super) unsafe fn handle(h: HWND, msg: u32, _wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    Some(match msg {
        WM_MOUSEMOVE if drag::active() => { drag::moved(); 0 }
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
                    let clear = x >= ST.with_borrow(|s| sc(s.w as i32)) - sc(44);
                    if clear {
                        crate::notif::clear();
                        ST.with_borrow_mut(|s| {
                            s.note_queue.clear();
                            s.flash_prio(G_BELL, t!("Все уведомления очищены", "All notifications cleared", tw: "通知已全部清除", zh: "通知已全部清除", es: "Avisos borrados", uk: "Сповіщення очищено").to_string(), -1, 1500, Prio::Note);
                            s.dirty = true;
                        });
                    } else if crate::notif::open_note(&n) {
                        if n.id != 0 {
                            crate::notif::dismiss(n.id);
                        }
                        ST.with_borrow_mut(|s| { s.hud = None; feed::next_note(s); s.dirty = true; });
                    } else {
                        ST.with_borrow_mut(|s| {
                            s.flash_prio(G_BELL, t!("Не удалось открыть приложение, уведомление сохранено", "Could not open the app; notification kept", tw: "打不開對應應用，通知已保留", zh: "打不开对应应用，通知已保留", es: "No se pudo abrir la app; aviso guardado", uk: "Не вдалося відкрити програму; сповіщення збережено").to_string(), -1, 2500, Prio::Note);
                            s.dirty = true;
                        });
                    }
                    SetTimer(host, TIMER, FRAME_MS, None);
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
                Some((_, Btn::Output)) => next_output(),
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
