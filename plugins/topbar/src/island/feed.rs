//! topbar: Dynamic Island media watcher, notifications, and HUD announcements.

use super::*;

/// Creates the window once (on the bar's thread) and shows or hides it for the setting. Safe to call any time.
pub(crate) unsafe fn update() {
    if !on() {
        ST.with_borrow_mut(|s| (s.pinned, s.hover) = (false, false));
        agent::CAN_SHOW.store(false, Relaxed);
    } else if agent::hooks::installed() {
        agent::pipe::serve(card::changed);
    }
    if ST.with_borrow(|s| s.hwnd.is_null()) {
        if !on() && !hud_on() && ST.with_borrow(|s| s.hud.is_none() && s.timer_end == 0) {
            return; // nothing to make until it is switched on
        }
        screens::close_foreign(); // a stale copy from before an uninstall/reinstall must not stand beside ours
        let hi = GetModuleHandleW(null());
        let class = wide(CLASS);
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() });
        // click-through until it is opened: at rest and while it shows a change it must never take a click
        let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
        let h = CreateWindowExW(ex, class.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hi, null());
        if h.is_null() {
            return;
        }
        frameless(h); // square corners, no DWM border, no NC rendering: the pill draws its own rim
        let start = if winrust_common::motion::enabled() {
            (NUB.0 * 0.5, 2.0) // grows in from a dot
        } else {
            dims_note(target(false, false, rest_mode(), false, covered(), false), &capsule_plan(false, false, covered()), false, false)
        };
        ST.with_borrow_mut(|s| {
            s.hwnd = h;
            HWND_ISL.store(h as isize, Relaxed);
            (s.w, s.h) = start;
        });
    }
    if on() || hud_on() {
        poll_media();
        watch_media();
    }
    let h = ST.with_borrow_mut(|s| {
        s.dirty = true;
        s.hwnd
    });
    screens::sync(h);
    winrust_common::frames::next(h, TIMER); // step() fades it in or out and slows the timer when it rests
}

/// Reads the media session on a worker thread (WinRT calls wait); one at a time.
pub(super) fn poll_media() {
    crate::shared::spawn_one(&POLLING, crate::quick::read_media);
}

/// Windows' media events: a new track, play / pause, or another player taking over are read and shown at once
/// (the poll alone showed them up to a second and a half late). The handlers run on WinRT's threads.
pub(super) fn watch_media() {
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if WATCHING.swap(true, Relaxed) {
        return;
    }
    let started = crate::shared::spawn(|| {
        use windows::Foundation::TypedEventHandler;
        use windows::Media::Control::{GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager};
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let Ok(mgr) = Manager::RequestAsync().and_then(|a| a.join()) else {
            WATCHING.store(false, Relaxed);
            return; // the poll still works
        };
        fn refresh() {
            crate::quick::read_media();
            let h = HWND_ISL.load(Relaxed) as HWND;
            if !h.is_null() {
                unsafe { PostMessageW(h, WM_MEDIA, 0, 0) };
            }
        }
        // the session whose events we hear, with its two tokens; swapped when another player becomes current
        static CUR: std::sync::Mutex<Option<(Session, i64, i64)>> = std::sync::Mutex::new(None);
        fn hook(m: &Manager) {
            let mut cur = CUR.lock().unwrap();
            if let Some((old, a, b)) = cur.take() {
                let _ = old.RemoveMediaPropertiesChanged(a);
                let _ = old.RemovePlaybackInfoChanged(b);
            }
            if let Some(s) = crate::quick::preferred_session(m) {
                let a = s.MediaPropertiesChanged(&TypedEventHandler::new(|_, _| {
                    refresh();
                    Ok(())
                }));
                let b = s.PlaybackInfoChanged(&TypedEventHandler::new(|_, _| {
                    refresh();
                    Ok(())
                }));
                *cur = Some((s, a.unwrap_or(0), b.unwrap_or(0)));
            }
        }
        hook(&mgr);
        let _ = mgr.CurrentSessionChanged(&TypedEventHandler::new(|m: windows::core::Ref<Manager>, _| {
            if let Some(m) = m.as_ref() {
                hook(m);
            }
            refresh();
            Ok(())
        }));
        loop {
            std::thread::park(); // keeps the manager, and with it the subscription, alive
            let _ = &mgr;
        }
    });
    if !started {
        WATCHING.store(false, Relaxed);
    }
}

/// A maximized window is under the island (on this screen, in front). Our own menus and the bar do not count:
/// the answer stays what it was while one of them has the focus.
pub(super) unsafe fn covered() -> bool {
    thread_local! { static LAST: Cell<bool> = const { Cell::new(false) }; }
    let fg = GetForegroundWindow();
    let mut pid = 0;
    GetWindowThreadProcessId(fg, &mut pid);
    if fg.is_null() || pid == std::process::id() {
        return LAST.get();
    }
    let mut r: RECT = zeroed();
    GetWindowRect(fg, &mut r);
    let cx = crate::barmon::left() + crate::barmon::width() / 2;
    let v = IsZoomed(fg) != 0 && r.left <= cx && r.right > cx && r.top <= top_y() && r.bottom > top_y() + sc(16);
    LAST.set(v);
    v
}

/// A change shown on the bar thread when alerts are enabled.
pub(super) fn announce(glyph: &'static str, text: &str, ms: u64, prio: Prio) {
    announce_action(glyph, text, ms, prio, None);
}

/// The same, carrying an action (copy the code / drag the screenshot out).
pub(super) fn announce_action(glyph: &'static str, text: &str, ms: u64, prio: Prio, action: Option<HudAction>) {
    if !alerting() {
        return;
    }
    let h = ST.with_borrow_mut(|s| {
        if !s.hwnd.is_null() {
            match action {
                Some(a) => { s.flash_action(glyph, text.to_string(), ms, prio, a); }
                None => { s.flash_prio(glyph, text.to_string(), -1, ms, prio); }
            }
        }
        s.hwnd
    });
    if !h.is_null() {
        unsafe { winrust_common::frames::next(h, TIMER) };
    }
}

/// A reminder fell due.
pub(crate) fn remind(text: &str) {
    announce(G_BELL, text, 6000, Prio::Urgent);
}

/// A notification came in: a phone-style push on the island for every app (WeChat, QQ, ...),
/// shown 3 s, then folded away; several queue up and take turns. Clicking opens the app/message,
/// the cross at the right clears every notification at once. A login code in it (read only from
/// this machine's notifications, never sent anywhere) is shown big with one click to copy.
pub(crate) fn note(n: crate::notif::Note) {
    if code_on() {
        if let Some(code) = pure::extract_code(&n.text) {
            let line = tf!("Код входа: {code} · нажмите, чтобы скопировать", "Login code: {code} · click to copy (stays on this PC)", tw: "登入驗證碼 {code} · 點按複製（只在本機）", zh: "登录验证码 {code} · 点按复制（只在本机）", es: "Código: {code} · clic para copiar", uk: "Код входу: {code} · натисніть, щоб скопіювати");
            announce_action(G_KEYS, &line, 12_000, Prio::Urgent, Some(HudAction::Code(code)));
            return;
        }
    }
    if !alerting() {
        return;
    }
    let h = ST.with_borrow_mut(|s| {
        if s.hud.as_ref().is_some_and(|h| !h.expired(now())) {
            if s.note_queue.len() < 20 && !s.note_queue.iter().any(|q| q.id != 0 && q.id == n.id) {
                s.note_queue.push_back(n);
            }
        } else {
            show_note(s, n);
        }
        s.hwnd
    });
    if !h.is_null() {
        unsafe { winrust_common::frames::next(h, TIMER) };
    }
}

/// Puts one push on the island for 3 s.
pub(super) fn show_note(s: &mut State, n: crate::notif::Note) {
    let line = if n.text.is_empty() { n.app.clone() } else if n.app.is_empty() { n.text.clone() } else { format!("{}: {}", n.app, n.text.lines().next().unwrap_or("")) };
    s.flash_action(G_BELL, line, 3000, Prio::Note, HudAction::Note(n));
}

/// After a push folds away (or is opened), the next queued one shows.
pub(super) fn next_note(s: &mut State) {
    if s.hud.is_none() {
        if let Some(n) = s.note_queue.pop_front() {
            show_note(s, n);
        }
    }
}

/// A screenshot or a recording just finished: it flies into the pill and waits there — drag it
/// straight into a chat or a folder, or click it to annotate in the editor.
pub(crate) fn shot_file(path: &str, text: &str) {
    if path.is_empty() {
        shot(text);
        return;
    }
    let name = home::short_name(path);
    let line = tf!("{name} · перетащите или нажмите для правки", "{name} · drag out, or click to annotate", tw: "{name} · 可拖出，或點按標註", zh: "{name} · 可拖出，或点按标注", es: "{name} · arrastra o clic para anotar", uk: "{name} · перетягніть або натисніть для правки");
    announce_action(G_SHOT, &line, 6000, Prio::Shot, Some(HudAction::Shot(path.to_string())));
}

/// A screenshot or a recording just finished, without its file: flash the words only.
pub(crate) fn shot(text: &str) {
    announce(G_SHOT, text.lines().next().unwrap_or(text), 3000, Prio::Shot);
}

/// A short confirmation the user asked for (a copied result): over a notification, under a screenshot.
pub(crate) fn toast(text: &str) {
    announce(G_BELL, text, 2500, Prio::Note);
}

/// Sets the island timer for `secs` seconds (Start's `timer 10`): the countdown shows in the pill and
/// rings at the end, like the timer button. The island is made even when it is switched off, so the
/// countdown and the ring are not lost.
pub(crate) fn set_timer(secs: u64) {
    let secs = secs.clamp(1, 7200);
    let m = secs / 60;
    let label = if secs.is_multiple_of(60) {
        tf!("Таймер на {m} мин", "Timer set for {m} min", zh: "已设 {m} 分钟计时", tw: "已設定 {m} 分鐘計時", es: "Temporizador de {m} min", uk: "Таймер на {m} хв", fr: "Minuteur de {m} min", de: "Timer auf {m} Min. gestellt", tr: "{m} dakikalık zamanlayıcı kuruldu")
    } else {
        tf!("Таймер на {secs} с", "Timer set for {secs} s", zh: "已设 {secs} 秒计时", tw: "已設定 {secs} 秒計時", es: "Temporizador de {secs} s", uk: "Таймер на {secs} с", fr: "Minuteur de {secs} s", de: "Timer auf {secs} s gestellt", tr: "{secs} saniyelik zamanlayıcı kuruldu")
    };
    ST.with_borrow_mut(|s| {
        s.timer_end = now() + secs * 1000;
        s.flash_prio(G_TIMER, label, -1, 2500, Prio::Note); // asked for: shown even when alerts are quiet
    });
    unsafe { update() };
}

/// From the keyboard hook's thread: a volume key (0) or a lock key went down.
pub(crate) fn keys(kind: usize) {
    let h = HWND_ISL.load(Relaxed) as HWND;
    if !h.is_null() {
        unsafe { PostMessageW(h, WM_KEYS, kind, 0) };
    }
}

pub(super) fn vol_glyph(pct: i32) -> &'static str {
    match pct {
        0 => "\u{E992}",
        1..=33 => "\u{E993}",
        34..=66 => "\u{E994}",
        _ => "\u{E995}",
    }
}

/// Says that Caps, Num or Scroll Lock changed.
pub(super) unsafe fn lock_state(h: HWND, wp: WPARAM, lp: LPARAM) {
    if hud_on() {
        let msg = match (wp as u16, lp != 0) {
            (VK_SCROLL, true) => t!("Scroll Lock включён", "Scroll Lock on", zh: "滚动锁定已开", tw: "捲動鎖定已開啟", ja: "Scroll Lock オン", pt: "Scroll Lock ativado", cs: "Scroll Lock zapnutý", es: "Bloq Despl activado", de: "Rollen ein", fr: "Arrêt défil. activé", tr: "Scroll Lock açık", ko: "Scroll Lock 켜짐", uk: "Scroll Lock увімкнено"),
            (VK_SCROLL, false) => t!("Scroll Lock выключен", "Scroll Lock off", zh: "滚动锁定已关", tw: "捲動鎖定已關閉", ja: "Scroll Lock オフ", pt: "Scroll Lock desativado", cs: "Scroll Lock vypnutý", es: "Bloq Despl desactivado", de: "Rollen aus", fr: "Arrêt défil. désactivé", tr: "Scroll Lock kapalı", ko: "Scroll Lock 꺼짐", uk: "Scroll Lock вимкнено"),
            (VK_NUMLOCK, true) => t!("Num Lock включён", "Num Lock on", zh: "数字锁定已开", es: "Bloq Num activado", tw: "Num Lock 已開啟", uk: "Num Lock увімкнено", fr: "Verr. num. activé", de: "Num-Taste ein", tr: "Num Lock açık"),
            (VK_NUMLOCK, false) => t!("Num Lock выключен", "Num Lock off", zh: "数字锁定已关", es: "Bloq Num desactivado", tw: "Num Lock 已關閉", uk: "Num Lock вимкнено", fr: "Verr. num. désactivé", de: "Num-Taste aus", tr: "Num Lock kapalı"),
            (_, true) => t!("Caps Lock включён", "Caps Lock on", zh: "大写锁定已开启", es: "Bloq Mayús activado", tw: "Caps Lock 已開啟", uk: "Caps Lock увімкнено", fr: "Verr. maj. activé", de: "Feststelltaste ein", tr: "Caps Lock açık"),
            (_, false) => t!("Caps Lock выключен", "Caps Lock off", zh: "大写锁定已关闭", es: "Bloq Mayús desactivado", tw: "Caps Lock 已關閉", uk: "Caps Lock вимкнено", fr: "Verr. maj. désactivé", de: "Feststelltaste aus", tr: "Caps Lock kapalı"),
        };
        ST.with_borrow_mut(|s| s.answer(G_KEYS, msg.to_string(), -1, 1500));
        winrust_common::frames::next(h, TIMER);
    }
}

/// A natural-language event typed in the calendar ("明天下午3点牙医") as a reminder, if it says
/// both a day and a time. The plain "HH:MM text" parser keeps everything else.
pub(crate) fn natural_reminder(text: &str, now: (i32, i32, i32, i32, i32)) -> Option<crate::rem::Rem> {
    let (at, title) = pure::natural_event(text, (now.0, now.1, now.2))?;
    Some(crate::rem::Rem { at, text: title, every: crate::rem::Every::Once })
}
