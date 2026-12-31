//! The island's permission card for Claude Code (crate::agent): who asks, the whole call, and three buttons.
//! The agent bubble's click and hover text live here too: a needs-me bubble (waiting / done / failed) is one
//! big button that jumps to the session's terminal, and so is the agent line of the open island while it works.
use super::*;
use crate::agent::{Phase, event};

/// Waiting amber, done green, failed red: the bubble's three dots (working spins in the accent instead).
pub(super) const AMBER: u32 = rgb(255, 176, 0);
pub(super) const GREEN: u32 = rgb(48, 209, 88);
pub(super) const RED: u32 = rgb(255, 69, 58);

pub(super) fn phase_color(phase: Phase, accent: u32) -> u32 {
    match phase {
        Phase::Working => accent,
        Phase::Waiting => AMBER,
        Phase::Done => GREEN,
        Phase::Failed => RED,
    }
}

/// The bubble's main line: what the session does, or what it waits for (with the wait past a minute).
pub(super) fn bubble_line(b: &agent::Bubble, now: u64) -> String {
    match b.phase {
        Phase::Working | Phase::Failed => b.line.clone(),
        Phase::Done => format!("{} · {}", b.project, t!("готово", "done", zh: "完成", tw: "完成", es: "listo", uk: "готово")),
        Phase::Waiting if b.long_wait(now) => {
            let wait = agent::wait_text(b.waited_ms(now));
            tf!("{} · ждёт {}", "{} · waiting {}", zh: "{} · 已等待 {}", tw: "{} · 已等待 {}", es: "{} · esperando {}", uk: "{} · чекає {}", b.project, wait)
        }
        Phase::Waiting => format!("{} · {}", b.project, t!("ждёт подтверждения", "waiting for you", zh: "等待你确认", tw: "等待你確認", es: "esperando tu confirmación", uk: "чекає на підтвердження")),
    }
}

/// What resting the pointer on the bubble (or on the open island's agent line) explains, click included.
pub(super) fn explain(b: &agent::Bubble, now: u64) -> String {
    match b.phase {
        Phase::Working => t!("Claude работает · щелчок — к его терминалу", "Claude is working · click to jump to its terminal", zh: "Claude 正在工作 · 点击直达它的终端", tw: "Claude 正在工作 · 點按直達它的終端機", es: "Claude está trabajando · clic para ir a su terminal", uk: "Claude працює · клацніть, щоб перейти до його термінала").to_string(),
        Phase::Waiting if b.long_wait(now) => {
            let wait = agent::wait_text(b.waited_ms(now));
            tf!("Ждёт уже {} · щелчок — к его терминалу", "Waiting {} already · click to jump to its terminal", zh: "已等待 {} · 点击直达它的终端", tw: "已等待 {} · 點按直達它的終端機", es: "Esperando desde hace {} · clic para ir a su terminal", uk: "Чекає вже {} · клацніть, щоб перейти до його термінала", wait)
        }
        Phase::Waiting => t!("Ждёт вашего подтверждения · щелчок — к его терминалу", "Waiting for your confirmation · click to jump to its terminal", zh: "等待你确认 · 点击直达它的终端", tw: "等待你確認 · 點按直達它的終端機", es: "Esperando tu confirmación · clic para ir a su terminal", uk: "Чекає на ваше підтвердження · клацніть, щоб перейти до його термінала").to_string(),
        Phase::Done => t!("Готово · щелчок — к его терминалу", "Done · click to jump to its terminal", zh: "已完成 · 点击直达它的终端", tw: "已完成 · 點按直達它的終端機", es: "Listo · clic para ir a su terminal", uk: "Готово · клацніть, щоб перейти до його термінала").to_string(),
        Phase::Failed => t!("Шаг не удался · щелчок — к его терминалу", "A step failed · click to jump to its terminal", zh: "有一步失败 · 点击直达它的终端", tw: "有一步失敗 · 點按直達它的終端機", es: "Un paso falló · clic para ir a su terminal", uk: "Крок не вдався · клацніть, щоб перейти до його термінала").to_string(),
    }
}

pub(super) const SIZE: (f32, f32) = (380.0, 160.0);
const TEXT: (i32, i32) = (348, 64); // the box for the call, logical px

/// Deny, "In terminal" and Allow along the bottom.
pub(super) fn buttons(w: i32, h: i32) -> [(RECT, Btn); 3] {
    let gap = sc(8);
    let bw = (w - sc(32) - 2 * gap) / 3;
    let at = |i: i32| RECT { left: sc(16) + i * (bw + gap), top: h - sc(40), right: sc(16) + i * (bw + gap) + bw, bottom: h - sc(12) };
    [(at(0), Btn::Deny), (at(1), Btn::Term), (at(2), Btn::Allow)]
}

pub(super) struct Colors {
    pub bg: u32,
    pub white: u32,
    pub dim: u32,
    pub accent: u32,
}

pub(super) unsafe fn draw(dc: HDC, w: i32, h: i32, top: i32, hot: Option<Btn>, title: HFONT, small: HFONT, c: Colors) {
    // waiting a minute or more: an amber rim that breathes, inside the mask the glass already drew
    if agent::card_long_wait(now()).is_some() {
        let pulse = if winrust_common::motion::enabled() { 0.55 + 0.35 * ((now() as f32 / 300.0).sin() * 0.5 + 0.5) } else { 0.9 };
        round_fill(dc, RECT { left: 0, top: 0, right: w, bottom: h }, mix(c.bg, AMBER, pulse), sc(56) as f32);
        round_fill(dc, RECT { left: sc(2), top: sc(2), right: w - sc(2), bottom: h - sc(2) }, c.bg, sc(52) as f32);
    }
    let mut a = agent::lock();
    let Some(card) = a.card.as_mut() else { return };
    let waited = now().saturating_sub(card.since);
    let y = |v: i32| top + sc(v);
    let row = |t: i32, b: i32| RECT { left: sc(16), top: y(t), right: w - sc(16), bottom: y(b) };
    round_fill(dc, RECT { left: sc(16), top: y(15), right: sc(24), bottom: y(23) }, AMBER, sc(8) as f32); // it waits on you
    SelectObject(dc, title);
    text(dc, &format!("Claude · {}", card.ask.project), RECT { left: sc(30), ..row(10, 28) }, c.white, DT_LEFT);
    if waited >= agent::LONG_WAIT_MS {
        let wait = agent::wait_text(waited);
        SelectObject(dc, small);
        text(dc, &tf!("ждёт {}", "waiting {}", zh: "已等待 {}", tw: "已等待 {}", es: "esperando {}", uk: "чекає {}", wait), row(10, 28), AMBER, DT_RIGHT);
    }
    SelectObject(dc, small);
    text(dc, &card.ask.tool, row(28, 44), mix(c.accent, c.white, 0.35), DT_LEFT); // some accents are too dark on black
    let what = event::detail(&card.ask.input);
    let mut wide: Vec<u16> = what.chars().take(2000).collect::<String>().encode_utf16().collect();
    let flags = DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX | DT_EXPANDTABS;
    let mut size = RECT { left: 0, top: 0, right: sc(TEXT.0), bottom: 0 };
    if !wide.is_empty() {
        DrawTextW(dc, wide.as_ptr(), wide.len() as i32, &mut size, flags | DT_CALCRECT);
    }
    // judged once the card has its full width: while it grows nothing can be allowed anyway
    let grown = w >= sc(SIZE.0 as i32) - 2;
    card.fits = grown && what.chars().count() <= 2000 && !event::deceptive(&what) && size.right <= sc(TEXT.0) && size.bottom <= sc(TEXT.1);
    let mut at = row(48, 48 + TEXT.1);
    SetTextColor(dc, c.white);
    if !wide.is_empty() {
        DrawTextW(dc, wide.as_mut_ptr(), wide.len() as i32, &mut at, flags);
    }
    if grown && card.shown == 0 {
        card.shown = now();
    }
    let ready = card.fits && now() >= card.shown + agent::ARM_MS;
    let fits = card.fits;
    drop(a);
    if h < sc(SIZE.1 as i32) - 2 {
        return;
    }
    SelectObject(dc, title);
    for (r, b) in buttons(w, h) {
        let is_hot = hot == Some(b);
        let (label, fill, ink) = match b {
            Btn::Deny => (t!("Отклонить", "Deny", zh: "拒绝", tw: "拒絕", es: "Denegar", uk: "Відхилити"), mix(c.bg, c.white, if is_hot { 0.22 } else { 0.11 }), c.white),
            Btn::Term => (t!("В терминале", "In terminal", zh: "在终端中", tw: "在終端機中", es: "En la terminal", uk: "У терміналі"), mix(c.bg, c.white, if is_hot { 0.22 } else { 0.11 }), c.white),
            _ if !fits => (t!("Не помещается", "Too long", zh: "内容过长", tw: "內容過長", es: "Demasiado largo", uk: "Не вміщується"), mix(c.bg, c.white, 0.05), c.dim),
            _ => (t!("Разрешить", "Allow", zh: "允许", tw: "允許", es: "Permitir", uk: "Дозволити"), mix(c.bg, c.accent, if !ready { 0.25 } else if is_hot { 0.85 } else { 0.65 }), if ready { c.white } else { c.dim }),
        };
        round_fill(dc, r, fill, (r.bottom - r.top) as f32);
        text(dc, label, r, ink, DT_CENTER);
    }
}

/// From the pipe's threads.
pub(super) fn changed() {
    let h = HWND_ISL.load(Relaxed) as HWND;
    if !h.is_null() {
        unsafe { PostMessageW(h, WM_AGENT, 0, 0) };
    }
}

/// The agent said something: the bubble (or the card) is the news, drawn at the next step.
pub(super) fn notice() {
    ST.with_borrow_mut(|s| s.dirty = true);
}

/// While a card is up its buttons are the only ones. Otherwise the bubble is one button (`Btn::Term`, the
/// terminal): the whole pill while it needs the user (tick.rs keeps it clickable then), and the agent line of
/// the open island while it works — the rects draw.rs paints those texts into.
pub(super) unsafe fn button_at(x: i32, y: i32) -> Option<Option<(RECT, Btn)>> {
    let (w, h, open, hud) = ST.with_borrow(|s| (sc(s.w as i32), sc(s.h as i32), s.hover || s.pinned, s.hud.is_some()));
    if agent::lock().card.is_some() {
        return Some(buttons(w, h).into_iter().find(|(r, _)| hit(r, x, y)));
    }
    let b = agent::bubble(now())?;
    if hud {
        return None; // a change is showing over the bubble: its click is its own
    }
    let rect = if b.phase.needs_me() && h <= sc(40) { // the pill itself, not a panel it is shrinking from
        RECT { left: 0, top: 0, right: w, bottom: h }
    } else if open && has_controls(h) {
        let top = if notch() { sc(NOTCH_EXTRA as i32) } else { 0 };
        if media().is_some() {
            RECT { left: sc(60), top: top + sc(31), right: w - sc(16), bottom: top + sc(47) } // the artist line, the agent's while it works
        } else {
            RECT { left: sc(9), top: h - sc(31), right: (w - sc(104)).max(sc(60)), bottom: h - sc(7) } // the date line, likewise
        }
    } else {
        return None;
    };
    Some(hit(&rect, x, y).then_some((rect, Btn::Term)))
}

pub(super) fn click(b: Btn) {
    if agent::lock().card.is_some() {
        agent::answer(match b { Btn::Deny => "deny", Btn::Allow => "allow", _ => "" }, now());
        return;
    }
    jump();
}

/// Click / shortcut: raise the session's terminal, or say plainly that it cannot be told apart — the hooks
/// never told us which window it is, and guessing would raise the wrong one.
pub(super) fn jump() {
    let Some(b) = agent::bubble(now()) else {
        flash(t!("Агент сейчас не ждёт и не работает", "No agent is waiting or working right now", zh: "现在没有 agent 在等待或工作", tw: "現在沒有 agent 在等待或工作", es: "Ningún agente está esperando o trabajando ahora", uk: "Зараз жоден агент не чекає і не працює"));
        return;
    };
    if !agent::jump::to_terminal(&b.project) {
        flash(t!("Не удалось найти окно его терминала", "Could not tell which window is its terminal", zh: "找不到它所在的终端窗口", tw: "找不到它所在的終端機視窗", es: "No se pudo identificar la ventana de su terminal", uk: "Не вдалося знайти вікно його термінала"));
    }
}

fn flash(text: &str) {
    ST.with_borrow_mut(|s| {
        s.flash_prio("\u{E73E}", text.to_string(), -1, 3000, Prio::Note);
        s.dirty = true;
    });
}

/// The bubble's mark at (`cx`, `mid`): eight dots chasing each other while the agent works (a plain accent dot
/// with Windows' animation effects off), else the phase's dot — amber waiting, green done, red failed.
pub(super) unsafe fn mark(dc: HDC, cx: i32, mid: i32, b: &agent::Bubble, phase: f32, accent: u32, bg: u32) {
    if b.phase != agent::Phase::Working || !winrust_common::motion::enabled() {
        let c = phase_color(b.phase, accent);
        round_fill(dc, RECT { left: cx - sc(4), top: mid - sc(4), right: cx + sc(4), bottom: mid + sc(4) }, c, sc(8) as f32);
        return;
    }
    for i in 0..8 {
        let a = phase * 6.0 + i as f32 * std::f32::consts::TAU / 8.0;
        let (x, y) = (cx + (a.cos() * sc(6) as f32).round() as i32, mid + (a.sin() * sc(6) as f32).round() as i32);
        let k = i as f32 / 8.0; // the head is bright, the tail fades into the glass
        round_fill(dc, RECT { left: x - sc(2), top: y - sc(2), right: x + sc(2), bottom: y + sc(2) }, mix(bg, accent, 0.25 + 0.75 * k), sc(4) as f32);
    }
}
