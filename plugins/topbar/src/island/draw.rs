//! topbar: Dynamic Island frame rendering.

use super::*;

/// Draws the island into a 32-bit top-down DIB and hands it to the layered window.
pub(super) unsafe fn render(hwnd: HWND, m: Option<&crate::quick::Media>, alert: bool) {
    let zoom = if alert { alert_scale() } else { 1.0 };
    let scaled = |px: i32| (px as f32 * SCALE.get() * zoom).round() as i32;
    let (lw, lh, alpha, phase, hot, timer_end, wheel_until, split, hover) = ST.with_borrow(|s| (s.w, s.h, s.alpha, s.phase, s.hot, s.timer_end, s.wheel_until, s.split, s.hover));
    // the Smooth capsules for this frame: mask, glass and contents all read the same plan
    let caps = capsule_plan(timer_end != 0, m.is_some_and(|m| m.playing), covered());
    let hud = ST.with_borrow(|s| s.hud.as_ref().map(|h| (h.glyph, h.text.clone(), h.level, matches!(h.action, Some(HudAction::Note(_))), s.note_queue.len() + 1)));
    let (w, h) = (sc(lw.round() as i32).max(2), sc(lh.round() as i32).max(2));
    let gap = top_y() - crate::barmon::top();

    let screen = GetDC(null_mut());
    let dc = CreateCompatibleDC(screen);
    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..zeroed() };
    let mut bits: *mut std::ffi::c_void = null_mut();
    let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bmp.is_null() || bits.is_null() {
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
        return;
    }
    let old = SelectObject(dc, bmp);
    let px = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);

    // 1. the mask in white, anti-aliased: the separate Smooth capsules while compact (the gaps
    // stay black, so clicks there fall through), merging into the one pill/panel as split -> 0
    px.fill(0);
    let radius = (h as f32).min(scaled(if notch() { 44 } else { 56 }) as f32); // corner diameter: a capsule while small, soft corners when open
    mask_shapes(dc, &caps, split, lw, lh, w, h, radius);
    let mask: Vec<u8> = px.iter().map(|p| (p >> 8 & 0xFF) as u8).collect(); // green channel = coverage

    // 2. the content: the island is Smooth in every style — dark glass capsules, near-white
    // text, the teal-violet accent and the flowing rim, whatever the bar around it wears
    let (bg, line, white, dim, accent) = (rgb(16, 18, 26), rgb(72, 78, 98), rgb(246, 248, 255), rgb(160, 166, 188), rgb(94, 234, 212));
    // the line at rest is a neutral grey, seen on a light and on a dark screen alike; it turns into the pill as it grows
    let grown = ((lh - NUB.1) / (COMPACT.1 - NUB.1)).clamp(0.0, 1.0);
    let (bg, line) = (mix(mix(bg, white, 0.5), bg, grown), mix(mix(bg, white, 0.5), line, grown));
    let wash = |k: f32| mix(bg, white, k);
    let dib = |c: u32| (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255); // COLORREF -> DIB pixel
    px.fill(dib(line));
    glass_shapes(dc, &caps, split, lw, lh, w, h, radius, 0xFF00_0000 | dib(bg), wash(0.14));
    SetBkMode(dc, TRANSPARENT as i32);
    winrust_common::dwrite::begin_text_frame(dc, w, h); // one pass for all the labels: an open frame draws a dozen
    let fonts = island_fonts(zoom);
    let top_pad = if notch() { scaled(NOTCH_EXTRA as i32) } else { 0 };
    let mid = top_pad + (h - top_pad) / 2;
    let (time, _) = clock_texts();
    let timer = timer_end != 0;
    let left_ms = timer_end.saturating_sub(now()) as i64 + 999;
    let asking = agent::lock().card.is_some();
    let bubble = agent::bubble(now());
    if asking && lh > COMPACT.1 + 8.0 {
        card::draw(dc, w, h, top_pad, hot, fonts.semi, fonts.small, card::Colors { bg, white, dim, accent });
    } else if !alert && !asking && lh > (COMPACT.1 + EXPANDED_IDLE.1) / 2.0 {
        // open
        let y = |v: i32| top_pad + sc(v);
        let btns = buttons(w, h, m.is_some(), timer, DATE_W.get());
        // what the button under the pointer does, in the place of the second line
        // the wheel just turned: name the level where the button labels go, for a moment
        let label: Option<String> = if now() < wheel_until {
            let (v, muted) = VOL.get();
            Some(if muted || v == 0 { t!("Без звука", "Muted", tw: "已靜音", zh: "已静音", es: "Silenciado", uk: "Без звуку").to_string() } else { tf!("Громкость {v}%", "Volume {v}%", tw: "音量 {v}%", zh: "音量 {v}%", es: "Volumen {v}%", uk: "Гучність {v}%") })
        } else { match hot {
            Some(Btn::Seek) => m.filter(|m| m.len > 0).map(|m| format!("{} / {}", mmss(pos_now(m)), mmss(m.len))),
            Some(Btn::Output) => Some(OUTPUT_NAME.with_borrow(|n| if n.is_empty() { t!("Устройство звука", "Sound output", tw: "音效輸出", zh: "声音输出", es: "Salida de sonido", uk: "Пристрій виведення звуку", fr: "Sortie audio", de: "Audioausgabe", tr: "Ses çıkışı").to_string() } else { n.clone() })),
            Some(Btn::Shot) => Some(t!("Снимок экрана", "Screenshot", tw: "截圖", zh: "截图", es: "Captura de pantalla", uk: "Знімок екрана", fr: "Capture d’écran", de: "Bildschirmfoto", tr: "Ekran görüntüsü").to_string()),
            Some(Btn::Timer) if timer => Some(t!("+5 мин, правый клик — стоп", "+5 min, right click stops", tw: "+5 分鐘，按右鍵停止", zh: "增加 5 分钟，右键停止", es: "+5 min, clic derecho detiene", uk: "+5 хв, права кнопка — стоп", fr: "+5 min, clic droit pour arrêter", de: "+5 Min., Rechtsklick beendet", tr: "+5 dk, sağ tık durdurur").to_string()),
            Some(Btn::Timer) => Some(t!("Таймер: 5 мин", "Timer: 5 min", tw: "計時器：5 分鐘", zh: "计时 5 分钟", es: "Temporizador: 5 min", uk: "Таймер: 5 хв", fr: "Minuteur : 5 min", de: "Timer: 5 Min.", tr: "Zamanlayıcı: 5 dk").to_string()),
            _ => None,
        } };
        // the header sits on its own glass card inside the panel (Smooth islands within islands)
        round_fill(dc, RECT { left: sc(8), top: y(6), right: w - sc(8), bottom: y(54) }, wash(0.06), sc(36) as f32);
        match m {
            Some(m) => {
                // top row: a tile in the accent's tint, title over artist, the equalizer while it plays
                let art = RECT { left: sc(14), top: y(12), right: sc(50), bottom: y(48) };
                round_fill(dc, art, mix(bg, accent, 0.28), sc(18) as f32);
                round_fill(dc, RECT { left: art.left + sc(3), top: art.top + sc(2), right: art.right - sc(3), bottom: art.top + sc(5) }, wash(0.20), sc(3) as f32);
                SelectObject(dc, fonts.art);
                text(dc, G_NOTE, art, accent, DT_CENTER);
                let right = w - sc(if m.playing { 44 } else { 16 });
                SelectObject(dc, fonts.title);
                let title = if m.title.is_empty() { t!("Без названия", "Untitled", ja: "タイトルなし", pt: "Sem título", zh: "无标题", es: "Sin título", de: "Ohne Titel", fr: "Sans titre", tr: "Başlıksız", tw: "未命名", uk: "Без назви") } else { &m.title };
                text(dc, title, RECT { left: sc(60), top: y(12), right, bottom: y(31) }, white, DT_LEFT);
                SelectObject(dc, fonts.small);
                match (&label, &bubble) {
                    (Some(l), _) => text(dc, l, RECT { left: sc(60), top: y(31), right, bottom: y(47) }, dim, DT_LEFT),
                    // resting here explains the agent and the line jumps to its terminal (card::button_at)
                    (None, Some(b)) => {
                        card::mark(dc, sc(66), y(39), b, phase, accent, bg);
                        text(dc, &card::explain(b, now()), RECT { left: sc(76), top: y(31), right, bottom: y(47) }, if hot == Some(Btn::Term) { white } else { dim }, DT_LEFT);
                    }
                    (None, None) => text(dc, &m.artist, RECT { left: sc(60), top: y(31), right, bottom: y(47) }, dim, DT_LEFT),
                }
                if m.playing {
                    equalizer(dc, w - sc(36), y(30), phase, accent);
                }
            }
            None => {
                // nothing playing: a big clock beside the buttons
                let end = btns.iter().filter(|(_, b)| *b != Btn::Date).map(|(r, _)| r.left).min().unwrap_or(w) - sc(6);
                SelectObject(dc, fonts.big);
                text(dc, &time, RECT { left: sc(16), top: y(8), right: end, bottom: y(42) }, white, DT_LEFT);
                // under them: the date and today's next reminder, the battery at the right
                let cy = h - sc(19);
                SelectObject(dc, fonts.small);
                match label {
                    Some(l) => text(dc, &l, RECT { left: sc(17), top: cy - sc(10), right: w - sc(16), bottom: cy + sc(10) }, dim, DT_LEFT),
                    None if bubble.is_some() => {
                        // the agent line instead of the date: it explains itself and jumps to the terminal
                        let b = bubble.as_ref().unwrap();
                        let (pct, ac) = BAT.get();
                        if hot == Some(Btn::Term) && has_controls(h) {
                            round_fill(dc, RECT { left: sc(9), top: h - sc(31), right: (w - sc(104)).max(sc(60)), bottom: h - sc(7) }, wash(0.16), sc(24) as f32);
                        }
                        card::mark(dc, sc(21), cy, b, phase, accent, bg);
                        text(dc, &card::explain(b, now()), RECT { left: sc(31), top: cy - sc(10), right: w - sc(if pct >= 0 { 92 } else { 16 }), bottom: cy + sc(10) }, if hot == Some(Btn::Term) { white } else { dim }, DT_LEFT);
                        if pct >= 0 {
                            battery(dc, RECT { left: w - sc(100), top: cy - sc(10), right: w - sc(16), bottom: cy + sc(10) }, pct, ac, if ac { card::GREEN } else if pct <= 15 { card::RED } else { dim }, dim, &fonts);
                        }
                    }
                    None => {
                        let (pct, ac) = BAT.get();
                        let line2 = match next_reminder() {
                            Some(r) => format!("{}   {r}", long_date()),
                            None => long_date(),
                        };
                        let right = w - sc(if pct >= 0 { 92 } else { 16 });
                        DATE_W.set(text_size(dc, fonts.small, &line2).0.min(right - sc(17)));
                        // the date opens the month: under the pointer it lights up like a button
                        let date_hot = hot == Some(Btn::Date);
                        if let Some((r, _)) = btns.iter().find(|(_, b)| *b == Btn::Date).filter(|_| date_hot && has_controls(h)) {
                            round_fill(dc, *r, wash(0.16), (r.bottom - r.top) as f32);
                        }
                        text(dc, &line2, RECT { left: sc(17), top: cy - sc(10), right, bottom: cy + sc(10) }, if date_hot { white } else { dim }, DT_LEFT);
                        if pct >= 0 {
                            let bat_c = if ac { rgb(48, 209, 88) } else if pct <= 15 { rgb(255, 69, 58) } else { dim };
                            battery(dc, RECT { left: w - sc(100), top: cy - sc(10), right: w - sc(16), bottom: cy + sc(10) }, pct, ac, bat_c, dim, &fonts);
                        }
                    }
                }
            }
        }
        // the home panel: to-dos, notifications, the next event, the last copy
        if home_on() && has_controls(h) {
            let lines = home::home_lines();
            let top = if m.is_some() { y(56) } else { y(50) };
            let bottom = if m.is_some() { h - sc(58) } else { h - sc(42) };
            for (i, line) in lines.iter().enumerate() {
                let rect = home_line_rect(w, m.is_some(), i);
                let ly = rect.top;
                if ly + sc(18) > bottom { break; }
                let k = if winrust_common::motion::enabled() { ((phase * 0.35 + i as f32 * 0.22).sin() * 0.5 + 0.5) * 0.10 + 0.05 } else { 0.10 }; // staggered shimmer, flat with reduced motion
                let k = if line.note.as_ref().is_some_and(|n| hot == Some(Btn::Note(n.id))) { 0.32 } else { k }; // a notification line lights up: it opens its app
                round_fill(dc, rect, mix(bg, accent, k), sc(18) as f32);
                SelectObject(dc, fonts.glyph);
                text(dc, line.glyph, RECT { left: sc(16), top: ly, right: sc(38), bottom: ly + sc(18) }, accent, DT_CENTER);
                SelectObject(dc, fonts.small);
                text(dc, &line.text, RECT { left: sc(40), top: ly, right: w - sc(16), bottom: ly + sc(18) }, white, DT_LEFT);
            }
            if lines.is_empty() {
                SelectObject(dc, fonts.small);
                text(dc, t!("Задач и уведомлений нет", "No to-dos or notifications", tw: "沒有待辦或通知", zh: "没有待办或通知", es: "Sin tareas ni avisos", uk: "Немає завдань чи сповіщень"), RECT { left: sc(16), top, right: w - sc(16), bottom: top + sc(18) }, dim, DT_LEFT);
            }
        }
        if has_controls(h) {
            for (r, b) in &btns {
                let d = (r.bottom - r.top) as f32;
                let is_hot = hot == Some(*b);
                if is_hot && *b != Btn::Date && *b != Btn::Seek {
                    // a clear accent ring round the button under the pointer, not just a lighter wash
                    let ring = RECT { left: r.left - sc(2), top: r.top - sc(2), right: r.right + sc(2), bottom: r.bottom + sc(2) };
                    round_fill(dc, ring, accent, d + sc(4) as f32);
                    round_fill(dc, *r, bg, d);
                }
                let gscale = if is_hot { 1.18 } else { 1.0 }; // the glyph grows (the bar's rule), the ring only frames it
                SelectObject(dc, scaled_font(fonts.glyph, gscale));
                match b {
                    Btn::Date => {} // drawn with the date line above
                    Btn::Seek => {
                        let Some(m) = m.filter(|m| m.len > 0) else { continue };
                        let (cy, th) = ((r.top + r.bottom) / 2, sc(if is_hot { 5 } else { 3 }).max(2));
                        let bar = RECT { left: r.left, top: cy - th / 2, right: r.right, bottom: cy - th / 2 + th };
                        round_fill(dc, bar, wash(0.18), th as f32);
                        let x = r.left + ((r.right - r.left) as i64 * pos_now(m) / m.len) as i32;
                        round_fill(dc, RECT { right: x.max(r.left + th), ..bar }, if is_hot { accent } else { winrust_common::style::flow_colour(winrust_common::style::flow_phase()) }, th as f32);
                    }
                    Btn::Play => {
                        round_fill(dc, *r, if is_hot { mix(accent, white, 0.15) } else { accent }, d);
                        text(dc, if m.is_some_and(|m| m.playing) { "\u{E769}" } else { "\u{E768}" }, expand(*r, gscale), on_accent(), DT_CENTER);
                    }
                    Btn::Prev | Btn::Next => {
                        if is_hot {
                            round_fill(dc, *r, wash(0.16), d);
                        }
                        text(dc, if *b == Btn::Prev { "\u{E892}" } else { "\u{E893}" }, expand(*r, gscale), white, DT_CENTER);
                    }
                    Btn::Timer if timer => {
                        round_fill(dc, *r, mix(bg, accent, if is_hot { 0.6 } else { 0.45 }), d);
                        SelectObject(dc, scaled_font(fonts.semi, gscale));
                        text(dc, &mmss(left_ms), expand(*r, gscale), white, DT_CENTER);
                    }
                    _ => {
                        round_fill(dc, *r, wash(if is_hot { 0.22 } else { 0.11 }), d);
                        let g = match b {
                            Btn::Output => G_OUTPUT,
                            Btn::Shot => G_SHOT,
                            _ => G_TIMER,
                        };
                        text(dc, g, expand(*r, gscale), white, DT_CENTER);
                    }
                }
            }
        }
    } else if h > scaled(16) {
        if let Some((glyph, line1, level, is_note, note_total)) = hud {
            // a change: its icon on a tinted circle, then a level or a line of text
            round_fill(dc, RECT { left: scaled(6), top: mid - scaled(11), right: scaled(28), bottom: mid + scaled(11) }, mix(bg, accent, 0.32), scaled(22) as f32);
            SelectObject(dc, fonts.glyph);
            text(dc, glyph, RECT { left: scaled(6), top: top_pad, right: scaled(28), bottom: h }, white, DT_CENTER);
            if level >= 0 {
                let (x0, x1, th) = (scaled(38), w - scaled(48), scaled(4).max(2));
                let bar = RECT { left: x0, top: mid - th / 2, right: x1, bottom: mid - th / 2 + th };
                round_fill(dc, bar, wash(0.2), th as f32);
                if level > 0 {
                    round_fill(dc, RECT { right: (x0 + (x1 - x0) * level.min(100) / 100).max(x0 + th), ..bar }, winrust_common::style::flow_colour(winrust_common::style::flow_phase()), th as f32);
                }
                SelectObject(dc, fonts.small);
                text(dc, &format!("{level}%"), RECT { left: w - scaled(46), top: top_pad, right: w - scaled(12), bottom: h }, dim, DT_RIGHT);
            } else {
                let badge = if is_note { pure::badge_text(note_total).filter(|_| note_total > 1) } else { None };
                SelectObject(dc, fonts.semi);
                text(dc, &line1, RECT { left: scaled(38), top: top_pad, right: w - scaled(if badge.is_some() { 82 } else if is_note { 44 } else { 14 }), bottom: h }, white, DT_LEFT);
                if let Some(badge) = badge {
                    // how many pushes wait behind this one, in their own pill before the cross
                    let pill = RECT { left: w - scaled(80), top: mid - scaled(9), right: w - scaled(46), bottom: mid + scaled(9) };
                    round_fill(dc, pill, accent, scaled(18) as f32);
                    SelectObject(dc, fonts.small);
                    text(dc, &badge, pill, on_accent(), DT_CENTER);
                }
                if is_note {
                    // the clear action on its own segment, like a capsule within the banner
                    round_fill(dc, RECT { left: w - scaled(44), top: mid - scaled(11), right: w - scaled(6), bottom: mid + scaled(11) }, wash(0.12), scaled(22) as f32);
                    SelectObject(dc, fonts.glyph);
                    text(dc, "\u{E711}", RECT { left: w - scaled(42), top: top_pad, right: w - scaled(8), bottom: h }, dim, DT_CENTER);
                }
            }
        } else if let Some(b) = bubble.filter(|_| lw > (COMPACT.0 + COMPACT_AGENT.0) / 2.0 && split < 0.5) {
            // the agent bubble keeps its own single pill (it replaces the capsules, tick.rs)
            if b.long_wait(now()) {
                let pulse = if winrust_common::motion::enabled() { 0.55 + 0.35 * ((now() as f32 / 300.0).sin() * 0.5 + 0.5) } else { 0.9 };
                round_fill(dc, RECT { left: 0, top: 0, right: w, bottom: h }, mix(bg, card::AMBER, pulse), h as f32);
                round_fill(dc, RECT { left: sc(2), top: sc(2), right: w - sc(2), bottom: h - sc(2) }, bg, (h - sc(4)) as f32);
            }
            card::mark(dc, sc(16), mid, &b, phase, accent, bg);
            SelectObject(dc, fonts.small);
            // resting on a needs-me pill explains it (and the whole pill jumps to the terminal)
            let line = if hover && b.phase.needs_me() { card::explain(&b, now()) } else { card::bubble_line(&b, now()) };
            text(dc, &line, RECT { left: sc(28), top: top_pad, right: w - sc(12), bottom: h }, if b.long_wait(now()) { card::AMBER } else { white }, DT_LEFT);
        } else {
            // the Smooth capsules: clock/timer, music, status and quick buttons, each on its own
            compact::draw(dc, &fonts, &compact::Ctx {
                caps: &caps, lw, lh, split, top_pad, time: &time, timer, left_ms,
                media: m, phase, hot, bg, white, dim, accent,
            });
        }
    }

    winrust_common::dwrite::finish_text_frame();

    // 3. coverage -> premultiplied alpha; GDI left alpha 0 everywhere, so it is set from the mask alone
    // the bar's transparency too; not in the macOS style, whose island is solid whatever the dock is made of
    let see = i18n::style::bar_opacity().max(55); // Smooth glass: translucent, never so see-through the text drowns
    let a_all = (alpha.clamp(0.0, 1.0) * 255.0 * see as f32 / 100.0) as u32;
    for (p, &c) in px.iter_mut().zip(mask.iter()) {
        let a = c as u32 * a_all / 255;
        let (r, g, b) = ((*p >> 16 & 255) * a / 255, (*p >> 8 & 255) * a / 255, (*p & 255) * a / 255);
        *p = a << 24 | r << 16 | g << 8 | b;
    }

    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    let (size, src) = (SIZE { cx: w, cy: h }, POINT { x: 0, y: 0 });
    screens::each(hwnd, |surface, area| {
        let dst = screens::origin(area, w, gap);
        UpdateLayeredWindow(surface, screen, &dst, &size, dc, &src, 0, &blend, ULW_ALPHA);
        if IsWindowVisible(surface) == 0 {
            SetWindowPos(surface, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    });
    ST.with_borrow_mut(|s| s.shown = true);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    ReleaseDC(null_mut(), screen);
}
