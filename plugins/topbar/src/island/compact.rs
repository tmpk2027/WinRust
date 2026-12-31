//! The compact island's capsule contents (Smooth): each capsule of capsules.rs draws
//! only its own real data inside its own rect — the clock/timer, the music, the stats,
//! the privacy/unread/battery status and the quick buttons. The shapes themselves
//! (mask, glass, flow rim) are draw.rs + gfx.rs; this file is what is written on them.

use super::capsules::{quick_buttons, rect, Cap, Capsule};
use super::*;

pub(super) struct Ctx<'a> {
    pub caps: &'a [Capsule],
    pub lw: f32,
    pub lh: f32,
    pub split: f32,
    pub top_pad: i32,
    pub time: &'a str,
    pub timer: bool,
    pub left_ms: i64,
    pub media: Option<&'a crate::quick::Media>,
    pub phase: f32,
    pub hot: Option<Btn>,
    pub bg: u32,
    pub white: u32,
    pub dim: u32,
    pub accent: u32,
}

pub(super) unsafe fn draw(dc: HDC, fonts: &Fonts, c: &Ctx) {
    let h = sc(c.lh.round() as i32);
    let mid = c.top_pad + (h - c.top_pad) / 2;
    let wash = |k: f32| mix(c.bg, c.white, k);
    for (i, cap) in c.caps.iter().enumerate() {
        let r = rect(c.caps, i, c.lw, c.lh, c.split);
        let line = RECT { top: c.top_pad, bottom: h, ..r };
        match cap.kind {
            Cap::Clock if c.timer => {
                SelectObject(dc, fonts.glyph);
                text(dc, G_TIMER, RECT { left: r.left + sc(10), right: r.left + sc(34), ..line }, c.accent, DT_CENTER);
                SelectObject(dc, fonts.semi);
                text(dc, &mmss(c.left_ms), RECT { left: r.left + sc(36), right: r.right - sc(10), ..line }, c.white, DT_CENTER);
            }
            Cap::Clock => {
                SelectObject(dc, fonts.semi);
                text(dc, c.time, line, c.white, DT_CENTER);
            }
            Cap::Music => {
                if let Some(m) = c.media {
                    equalizer(dc, r.left + sc(14), mid, c.phase, c.accent);
                    SelectObject(dc, fonts.small);
                    text(dc, &m.title, RECT { left: r.left + sc(44), right: r.right - sc(12), ..line }, c.white, DT_LEFT);
                }
            }
            Cap::Stats => {
                SelectObject(dc, fonts.small);
                text(dc, &crate::widgets::island_stats(), RECT { left: r.left + sc(14), right: r.right - sc(14), ..line }, c.dim, DT_CENTER);
            }
            Cap::Download => {
                if let Some(d) = home::download() {
                    SelectObject(dc, fonts.glyph);
                    text(dc, "\u{E896}", RECT { left: r.left + sc(8), right: r.left + sc(30), ..line }, c.accent, DT_CENTER);
                    SelectObject(dc, fonts.small);
                    let name: String = if d.name.chars().count() > 15 { d.name.chars().take(14).collect::<String>() + "…" } else { d.name.clone() };
                    text(dc, &format!("{name} · {}", home::fmt_size(d.size)), RECT { left: r.left + sc(30), right: r.right - sc(8), ..line }, c.white, DT_LEFT);
                }
            }
            Cap::Privacy => {
                let (mic, cam) = home::privacy();
                round_fill(dc, RECT { left: r.left + sc(12), top: mid - sc(4), right: r.left + sc(20), bottom: mid + sc(4) }, rgb(255, 149, 0), sc(8) as f32);
                SelectObject(dc, fonts.small);
                let word = match (mic, cam) {
                    (true, true) => t!("Микрофон и камера", "Mic & camera", tw: "麥克風・攝影機使用中", zh: "麦克风・摄像头使用中", es: "Micrófono y cámara", uk: "Мікрофон і камера"),
                    (true, false) => t!("Микрофон", "Microphone", tw: "麥克風使用中", zh: "麦克风使用中", es: "Micrófono", uk: "Мікрофон"),
                    _ => t!("Камера", "Camera", tw: "攝影機使用中", zh: "摄像头使用中", es: "Cámara", uk: "Камера"),
                };
                text(dc, word, RECT { left: r.left + sc(26), right: r.right - sc(8), ..line }, c.white, DT_LEFT);
            }
            Cap::Unread => {
                // the bell and its count on an accent pill inside the capsule
                if let Some(badge) = pure::badge_text(home::unread()) {
                    let pill = RECT { left: r.left + sc(6), top: mid - sc(9), right: r.right - sc(6), bottom: mid + sc(9) };
                    round_fill(dc, pill, c.accent, sc(18) as f32);
                    SelectObject(dc, fonts.glyph);
                    text(dc, G_BELL, RECT { left: pill.left + sc(2), right: pill.left + sc(20), ..line }, on_accent(), DT_CENTER);
                    SelectObject(dc, fonts.small);
                    text(dc, &badge, RECT { left: pill.left + sc(18), right: pill.right - sc(2), ..line }, on_accent(), DT_CENTER);
                }
            }
            Cap::Battery => {
                let (pct, ac) = BAT.get();
                if pct >= 0 {
                    let bat_c = if ac { rgb(48, 209, 88) } else if pct <= 15 { rgb(255, 69, 58) } else { c.dim };
                    battery(dc, RECT { left: r.left + sc(4), top: mid - sc(10), right: r.right - sc(6), bottom: mid + sc(10) }, pct, ac, bat_c, c.dim, fonts);
                }
            }
            Cap::Quick => {
                for (br, b) in quick_buttons(c.caps, c.lw, c.lh, c.split) {
                    let d = (br.bottom - br.top) as f32;
                    let is_hot = c.hot == Some(b);
                    if is_hot {
                        let ring = RECT { left: br.left - sc(2), top: br.top - sc(2), right: br.right + sc(2), bottom: br.bottom + sc(2) };
                        round_fill(dc, ring, c.accent, d + sc(4) as f32);
                        round_fill(dc, br, c.bg, d);
                    } else if b == Btn::Timer && c.timer {
                        round_fill(dc, br, mix(c.bg, c.accent, 0.45), d);
                    } else {
                        round_fill(dc, br, wash(0.11), d);
                    }
                    // the glyph itself grows under the pointer (the bar's rule), the ring only frames it
                    let gscale = if is_hot { 1.18 } else { 1.0 };
                    SelectObject(dc, scaled_font(fonts.glyph, gscale));
                    let g = match b { Btn::Output => G_OUTPUT, Btn::Shot => G_SHOT, _ => G_TIMER };
                    text(dc, g, expand(br, gscale), c.white, DT_CENTER);
                }
            }
        }
    }
}
