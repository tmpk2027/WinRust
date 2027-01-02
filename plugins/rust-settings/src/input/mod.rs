//! rust-settings: clicks, navigation and running commands.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

pub(super) static MAIN: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Whether `x` is over the column the rows are drawn in: the sidebar and the margins are not rows.
fn over_rows(cw: i32, dpi: i32, x: i32) -> bool {
    let (l, r) = col(cw, dpi);
    x >= l && x < r
}

/// The row under client y (device px), None above the rows or past the last one.
pub(super) fn row_at_scrolled(a: &App, cw: i32, x: i32, y: i32) -> Option<usize> {
    let p = |v: i32| (v as f64 * (a.dpi as f64 / 96.0)) as i32;
    if y < p(HEAD) || !over_rows(cw, a.dpi, x) {
        return None;
    }
    let rows = &a.pages.get(a.page)?.rows;
    row_at(y + p(a.scroll), p(ROWS_TOP), p(ROW_H), rows.len())
}

pub(super) fn click(x: i32, y: i32, cw: i32, ch: i32) -> Option<Act> {
    APP.with_borrow(|a| {
        let p = |v: i32| (v as f64 * (a.dpi as f64 / 96.0)) as i32;
        if x < p(SIDE) {
            return sidebar::at(a, x, y, ch).map(Act::Nav);
        }
        if chrome::on_track(a, cw, x, y) && view_max(a, cw, ch) > 0 {
            return Some(Act::Track(y));
        }
        if a.home {
            return overview::at(a, cw, x, y).map(|(i, part, r)| Act::Part(i, part, r));
        }
        if show_back(a) {
            let b = back_rect(cw, a.dpi);
            if x >= b.left && x < b.right && y >= b.top && y < b.bottom {
                return Some(Act::Home);
            }
        }
        if a.page == SECURITY_PAGE && security::is_home() {
            return security::card_at(cw, a.dpi, a.scroll, x, y).map(Act::SecCard);
        }
        if a.page == TOPBAR_PAGE && topbar_opts::is_home() {
            return topbar_opts::card_at(cw, a.dpi, a.scroll, x, y).map(Act::TopbarCard);
        }
        let rows = &a.pages.get(a.page)?.rows;
        let idx = row_at_scrolled(a, cw, x, y)?;
        let row = match rows.get(idx)? {
            Row::Hint(inner, _) => inner.as_ref(),
            r => r,
        };
        match row {
            Row::Cycle(_, _, op) if listed(*op) => {
                let ((left, right), top) = (col(cw, a.dpi), p(ROWS_TOP + ROW_H * idx as i32) - p(a.scroll));
                Some(Act::Pick(*op, idx, RECT { left, top, right: right - p(12), bottom: top + p(ROW_H) - p(8) }))
            }
            Row::Cycle(_, _, op) => Some(Act::Do(*op)),
            Row::Slider(_, src) => {
                let (l, r) = track(cw, a.dpi);
                (x >= l - p(12) && x <= r + p(12)).then_some(Act::Slide(*src, x))
            }
            // a service row opens its action list (start/stop/start type) like a Cycle row opens its values
            Row::Item(_, _, Cmd::Service(name)) => {
                rows::services::select(name);
                let ((left, right), top) = (col(cw, a.dpi), p(ROWS_TOP + ROW_H * idx as i32) - p(a.scroll));
                Some(Act::Pick(Op::ServiceAct, idx, RECT { left, top, right: right - p(12), bottom: top + p(ROW_H) - p(8) }))
            }
            // a scheduled-task row opens its action list (run/stop/enable/disable) the same way
            Row::Item(_, _, Cmd::Task(path)) => {
                rows::tasks::select(path);
                let ((left, right), top) = (col(cw, a.dpi), p(ROWS_TOP + ROW_H * idx as i32) - p(a.scroll));
                Some(Act::Pick(Op::TaskAct, idx, RECT { left, top, right: right - p(12), bottom: top + p(ROW_H) - p(8) }))
            }
            Row::Item(_, _, cmd) => Some(Act::Cmd(cmd.clone())),
            Row::Arrange(_) => Some(Act::Arr(x, y)),
            Row::Styles(k) => Some(Act::Gallery(x, *k)),
            Row::Walls(line, half) => {
                let (l, r) = col(cw, a.dpi);
                let c = look::column(x, l, r, live::PER_LINE)?;
                let v = line.get(c)?;
                let bin = live::in_own(&v.path) && live::remove_hit(a, cw, idx - *half as usize, c, x, y);
                Some(Act::Cmd(if bin { Cmd::RemoveVideo(v.path.clone()) } else { Cmd::Video(v.clone()) }))
            }
            Row::Swatches(_) => Some(Act::Swatch(x)),
            Row::Preview(_) | Row::BarPreview(..) => None,
            Row::BarPosition(_) => Some(Act::BarPos(x)),
            Row::PowerOrder => Some(Act::PowerPill(x)),
            Row::BarMenuItem(ci, _, first) => Some(Act::BarMenuChip(*ci, *first, x)),
            Row::Toggle { key, name, on_when, default, .. } => {
                let on = is_on(sys::dword(HKEY_CURRENT_USER, key, name), *on_when, *default);
                Some(Act::Flip(key, name, if on { 1 - on_when } else { *on_when }))
            }
            Row::Wifi(n, _) => Some(Act::Wifi(n.clone())),
            Row::Menu(e) => Some(Act::Menu(e.clsid.clone(), !e.on)),
            Row::Optional(id, ..) => Some(Act::Cmd(Cmd::PickUpdate(id.clone()))),
            Row::Adapter(ad, _) => Some(Act::Adapter(ad.guid.clone())), // the GUID, not the friendly name two cards can share
            Row::Switch(_, _, op) => Some(Act::Do(*op)),
            Row::Info(..) | Row::Header(_) | Row::State(..) | Row::Hint(..) => None,
        }
    })
}

/// Ends the confirmation of a display change: `keep` saves the mode, otherwise the saved one comes back.
pub(super) unsafe fn finish_confirm(hwnd: HWND, keep: bool) {
    unsafe {
        KillTimer(hwnd, 1);
        APP.with_borrow_mut(|a| a.pending = 0);
        match (keep, display::current()) {
            (true, Some(m)) if display::apply(m, true) && display::saved_as(m) => {
                // saved and read back: only now forget the old scale and
                // screen mode — clearing them before the save left a
                // refused save with nothing to revert those parts to
                display::keep_scale();
                display::keep_topology();
            }
            (true, _) => {
                // saving was refused or did not read back as saved: go back
                // rather than leave an unsaved mode — and say only what the
                // revert really did, never promise the old mode is back
                let back = display::revert();
                note(if back.all() {
                    t!("Не удалось сохранить режим дисплея: возвращён прежний режим", "Could not save the display mode: the previous mode is back", zh: "无法保存显示模式：已恢复原模式", tw: "無法儲存顯示模式：已恢復原模式").into()
                } else {
                    t!("Не удалось сохранить режим дисплея, и вернуть прежний полностью не вышло: проверьте разрешение, масштаб и режим экрана вручную", "Could not save the display mode, and going back did not fully work either: check the resolution, scale and screen mode by hand", zh: "显示模式保存失败，自动回退也没完全成功：请手动检查分辨率、缩放和屏幕模式", tw: "顯示模式儲存失敗，自動回退也沒完全成功：請手動檢查解析度、縮放和螢幕模式").into()
                });
            }
            _ => {
                // Esc / timeout: the automatic revert itself can be refused
                if !display::revert().all() {
                    note(t!("Автоматический возврат прежнего режима не полностью удался: проверьте разрешение, масштаб и режим экрана вручную", "Going back to the previous mode did not fully work: check the resolution, scale and screen mode by hand", zh: "自动回退到原模式没完全成功：请手动检查分辨率、缩放和屏幕模式", tw: "自動回退到原模式沒完全成功：請手動檢查解析度、縮放和螢幕模式").into());
                }
            }
        }
        InvalidateRect(hwnd, null(), 0);
    }
}

/// The rows that act on a click (the others open a list, see `choose`).
pub(super) unsafe fn display_or_mute(_hwnd: HWND, op: Op) {
    match op {
        Op::Mute => if !audio::set_mute(false, !audio::muted(false).unwrap_or(false)) { note(t!("Не удалось изменить звук: устройство не приняло изменение", "Could not change the sound: the device refused it", zh: "无法更改声音：设备拒绝了这次更改", tw: "無法變更聲音：裝置拒絕了這次變更").into()); },
        Op::MicMute => if !audio::set_mute(true, !audio::muted(true).unwrap_or(false)) { note(t!("Не удалось изменить микрофон: устройство не приняло изменение", "Could not change the microphone: the device refused it", zh: "无法更改麦克风：设备拒绝了这次更改", tw: "無法變更麥克風：裝置拒絕了這次變更").into()); },
        Op::Primary => if !display::make_primary() { note(t!("Не удалось сделать этот дисплей основным (или он уже основной)", "Could not make this display the main one (or it already is)", zh: "无法将此显示器设为主显示器（或它已经是主显示器）", tw: "無法將此顯示器設為主顯示器（或它已經是主顯示器）").into()); },
        Op::BarHere => {
            // the topbar reads the list once a second
            if let (Some(key), Some(on)) = (display::selected_key(), bar_here_on()) {
                let _ = winrust_common::bar_displays::set_hidden(&key, on);
            }
            bar_here_changed();
        }
        Op::Hdr => match display::hdr() {
            Some(on) if display::set_hdr(!on) => {}
            _ => note(t!("Не удалось изменить HDR на этом дисплее", "Could not change HDR on this display", zh: "无法更改此显示器的 HDR", tw: "無法變更此顯示器的 HDR").into()),
        },
        Op::Bt => {
            if let Some(on) = bt::state().bt {
                bt::set_bluetooth(!on, ping);
            }
        }
        Op::Air => {
            if let Some(on) = bt::state().air {
                bt::set_airplane(!on, ping);
            }
        }
        Op::Hot => {
            if let Some(on) = hotspot::state().on {
                hotspot::set(!on, ping);
            }
        }
        Op::PictureScreen => backdrop::next(),
        Op::LiveScreen | Op::LiveVolume | Op::LiveSpeed | Op::LiveFit | Op::LivePause => if let Err(e) = live::change(op) { note(e); },
        Op::DeskColor => wall::pick_color(_hwnd),
        Op::WallpaperLink => wall::link::start(_hwnd),
        Op::FwDomain | Op::FwPrivate | Op::FwPublic | Op::SmartScreen | Op::Pua | Op::EdgeSmartScreen | Op::EdgePua | Op::Cfa | Op::MemoryIntegrity => security::toggle(op),
        Op::HotName => unsafe { open_prompt(_hwnd, Prompt::HotName) },
        Op::HotPass => unsafe { open_prompt(_hwnd, Prompt::HotPass) },
        Op::Proxy => unsafe { open_prompt(_hwnd, Prompt::Proxy(false)) },
        Op::Pac => unsafe { open_prompt(_hwnd, Prompt::Proxy(true)) },
        Op::NightSchedule => unsafe { open_prompt(_hwnd, Prompt::NightSchedule) },
        Op::BarFlag(id) => topbar_opts::toggle_flag(id),
        Op::SysOpt(id) => { if let Some(m) = rows::system_opts::toggle(id) { note(m); } }
        Op::Slim(id) => rows::optimize::toggle(id, note),
        // HKLM HiberbootEnabled: without hibernation the switch is disabled and a click only explains why;
        // otherwise a click asks for administrator rights by default (one UAC prompt, see rows/admin_opts.rs)
        Op::FastStartup => match winrust_common::power::fast_startup_switch() {
            None => note(t!("Гибернация не включена, быстрый запуск недоступен: сначала включите гибернацию", "Hibernation is off, so Fast Startup is unavailable: turn hibernation on first", ja: "休止状態が無効なため高速スタートアップは使えません。先に休止状態を有効にしてください", pt: "A hibernação está desligada, então a Inicialização Rápida está indisponível: ative a hibernação primeiro", zh: "休眠尚未启用，快速启动不可用；请先启用休眠", cs: "Hibernace je vypnutá, takže Rychlé spuštění není k dispozici: nejprve zapněte hibernaci", es: "La hibernación está desactivada, así que el inicio rápido no está disponible: activa primero la hibernación", de: "Der Ruhezustand ist aus, daher ist der Schnellstart nicht verfügbar: zuerst den Ruhezustand einschalten", fr: "La veille prolongée est désactivée, le démarrage rapide est donc indisponible : activez d’abord la veille prolongée", tr: "Hazırda bekletme kapalı, bu yüzden Hızlı Başlatma kullanılamaz: önce hazırda bekletmeyi açın", tw: "休眠尚未啟用，快速啟動不可用；請先啟用休眠", ko: "최대 절전 모드가 꺼져 있어 빠른 시작을 사용할 수 없습니다. 먼저 최대 절전 모드를 켜세요", uk: "Гібернацію вимкнено, тому швидкий запуск недоступний: спочатку ввімкніть гібернацію").into()),
            Some(on) => if let Some(m) = rows::admin_opts::fast_startup(!on) { note(m); },
        },
        Op::Aurora => {
            if let Err(e) = glass::set_aurora_enabled(!glass::aurora_enabled()) {
                note(e.to_string());
            } else {
                unsafe { frame(_hwnd) };
            }
        }
        _ => {}
    }
}

/// Asks the window (from any thread) to read the page again.
pub(super) fn ping() {
    unsafe { PostMessageW(MAIN.load(std::sync::atomic::Ordering::Relaxed) as HWND, WM_REFRESH, 0, 0) };
}

/// Shows `s` in the bottom bar and reads the page again (from any thread).
pub(crate) fn note(s: String) {
    let b = Box::into_raw(Box::new(s));
    if unsafe { PostMessageW(MAIN.load(std::sync::atomic::Ordering::Relaxed) as HWND, WM_NOTE, 0, b as isize) } == 0 {
        drop(unsafe { Box::from_raw(b) });
    }
}


mod commands;
mod font;
mod nav;

pub(super) use commands::run_cmd;
pub(super) use font::{pick_ui_font, sync_ui_font_row};
pub(super) use nav::{
    clamp_scroll, close_subview, expand_adapter_by_guid, go_home, fill, goto, net_arrived, queue_net_properties, refresh_page, start_drag, view_max,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_side_margins_are_not_rows() {
        let (cw, dpi) = (940, 96);
        let (l, r) = col(cw, dpi);
        assert!(over_rows(cw, dpi, l) && over_rows(cw, dpi, r - 1), "the row column");
        assert!(!over_rows(cw, dpi, l - 1) && !over_rows(cw, dpi, r), "just outside it");
        assert!(!over_rows(cw, dpi, 0) && !over_rows(cw, dpi, cw - 1), "the sidebar and the scroll thumb");
        // a scaled display keeps the same rule
        let (l, r) = col(1400, 144);
        assert!(over_rows(1400, 144, l) && over_rows(1400, 144, r - 1) && !over_rows(1400, 144, r));
    }
}
