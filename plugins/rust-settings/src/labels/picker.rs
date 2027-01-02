//! Dropdown picker choices, selection handling, popup geometry, and hit-testing.

use super::{night_labels, orient_names, topo_name};
use crate::*;

/// Rows whose value is picked from a list (the others act on a click). Screen modes need a second screen.
pub(crate) fn listed(op: Op) -> bool {
    matches!(op, Op::SysOpt(0 | 3 | 4 | 9 | 27 | 29 | 30 | 31 | 32 | 33 | 34 | 35 | 38 | 44 | 47) | Op::Res | Op::Hz | Op::Orient | Op::Scale | Op::Monitor | Op::Plan | Op::PowerMode | Op::Screen | Op::Sleep | Op::Button { .. } | Op::SaverAt | Op::OutDev | Op::InDev | Op::AppOut(_) | Op::Night | Op::UiLang | Op::Region | Op::DeskIcon(_) | Op::Look(_) | Op::BarOpt(_) | Op::PictureScreen | Op::LiveScreen)
        || (matches!(op, Op::Topology) && display::connected() > 1)
}

/// The values a list offers and the index of the current one. None when there is nothing to choose.
pub(crate) fn choices(op: Op) -> Option<(Vec<String>, Option<usize>)> {
    let list = match op {
        Op::SysOpt(id) => rows::system_opts::choices(id),
        Op::ServiceAct => rows::services::choices()?,
        Op::TaskAct => rows::tasks::choices()?,
        Op::UiLang => (LANGS.iter().map(|l| l.name().to_string()).collect(), LANGS.iter().position(|l| *l == lang!())),
        Op::Region => region::choices(),
        Op::DeskIcon(id) => desk_icons::choices(id),
        Op::Look(id) => look::choices(id),
        Op::BarOpt(id) => topbar_opts::choices(id),
        Op::PictureScreen => backdrop::choices(),
        Op::LiveScreen => live::screen_choices(),
        Op::Res => {
            let (modes, c) = (display::modes(), display::current()?);
            let r = display::resolutions(&modes);
            (r.iter().map(|(w, h)| format!("{w} x {h}")).collect(), r.iter().position(|&x| x == (c.w, c.h)))
        }
        Op::Hz => {
            let (modes, c) = (display::modes(), display::current()?);
            let r = display::rates_at(&modes, c);
            (r.iter().map(|h| format!("{h} Hz")).collect(), r.iter().position(|&h| h == c.hz))
        }
        Op::Orient => (orient_names().iter().map(|s| s.to_string()).collect(), display::orientation().map(|o| o as usize)),
        Op::Scale => {
            let (v, i) = display::scales()?;
            (v.iter().map(|p| format!("{p}%")).collect(), Some(i))
        }
        Op::Monitor => (display::monitor_names(), Some(display::selected_index())),
        Op::Topology if display::connected() > 1 => {
            let cur = display::topology();
            (display::Topo::ALL.iter().map(|&t| topo_name(t).to_string()).collect(), display::Topo::ALL.iter().position(|&t| Some(t) == cur))
        }
        Op::OutDev | Op::InDev => {
            let d = audio::devices(matches!(op, Op::InDev));
            (d.iter().map(|d| d.name.clone()).collect(), d.iter().position(|d| d.default))
        }
        Op::AppOut(pid) => audio::app_out::choices(pid),
        Op::Night => (night_labels(), ext::NIGHT_STEPS.iter().position(|&k| k == ext::night_kelvin())),
        Op::Plan => power::plans(),
        Op::PowerMode => power_mode::choices(),
        Op::Button { battery, actions } => actions.choices(battery),
        Op::SaverAt => power::saver_levels(),
        Op::Screen => power::timeouts(power::Timeout::Screen),
        Op::Sleep => power::timeouts(power::Timeout::Sleep),
        _ => return None,
    };
    (!list.0.is_empty()).then_some(list)
}

/// Applies entry `i` of `choices(op)`. Display modes are temporary until confirmed (the 15 s countdown in the bottom bar).
pub(crate) unsafe fn choose(hwnd: HWND, op: Op, i: usize) {
    let confirm = || unsafe {
        APP.with_borrow_mut(|a| a.pending = CONFIRM_SECS);
        SetTimer(hwnd, 1, 1000, None);
    };
    let refused = || note(t!("Дисплей не принял изменение: прежний режим остался", "The display refused the change: the previous mode stayed", zh: "显示器拒绝了这次更改：已保持原模式", tw: "顯示器拒絕了這次變更：已保持原模式").into());
    let (modes, cur) = (display::modes(), display::current());
    match (op, cur) {
        (Op::Res, Some(c)) => {
            if let Some(&(w, h)) = display::resolutions(&modes).get(i) {
                let m = display::with_res(&modes, c, w, h);
                if m != c {
                    if display::apply(m, false) { confirm(); } else { refused(); }
                }
            }
        }
        (Op::Hz, Some(c)) => {
            if let Some(&hz) = display::rates_at(&modes, c).get(i) {
                if hz != c.hz {
                    if display::apply(display::Mode { hz, ..c }, false) { confirm(); } else { refused(); }
                }
            }
        }
        (Op::Orient, _) if display::orientation() != Some(i as u32) => {
            if display::set_orientation(i as u32, false) { confirm(); } else { refused(); }
        }
        (Op::Scale, _) => {
            if display::set_scale_index(i) { confirm(); } else { refused(); }
        }
        // not during the countdown: keep / revert act on the selected display
        (Op::Monitor, _) => if APP.with_borrow(|a| a.pending == 0) {
            display::select_monitor(i);
            bright::refresh(ping);
        },
        (Op::Look(id), _) => look::choose(id, i),
        (Op::DeskIcon(id), _) => desk_icons::choose(id, i),
        (Op::BarOpt(id), _) => topbar_opts::choose(id, i),
        (Op::PictureScreen, _) => backdrop::pick(i),
        (Op::LiveScreen, _) => live::pick_screen(i),
        (Op::UiLang, _) => {
            if let Some(&l) = LANGS.get(i) {
                if l != lang!() {
                    let written = winrust_common::set_lang(l);
                    // the titles and rows of this window are read again right away; the other programs follow the broadcast
                    let p = pages(); // outside the borrow, as in refresh_page
                    APP.with_borrow_mut(|a| a.pages = p);
                    unsafe { refresh_page(hwnd) };
                    note(if written {
                        t!(
                            "Язык изменён во всех программах WinRust.",
                            "Language changed in every WinRust program.",
                            ja: "すべての WinRust プログラムの言語を変更しました。",
                            pt: "Idioma alterado em todos os programas da WinRust.",
                            zh: "所有 WinRust 程序的语言都已切换。", es: "Idioma cambiado en todos los programas de WinRust.", de: "Die Sprache wurde in allen WinRust-Programmen geändert.", fr: "La langue a été changée dans tous les programmes WinRust.", tr: "Dil bütün WinRust programlarında değiştirildi.", tw: "所有 WinRust 程式的語言均已切換。", ko: "모든 WinRust 프로그램의 언어가 변경되었습니다.", uk: "Мову змінено в усіх програмах WinRust."
                        )
                    } else {
                        t!(
                            "Язык переключён только в этом окне: %APPDATA%\\WinRust\\lang.txt защищён от записи. Проверьте права на папку %APPDATA%\\WinRust.",
                            "Only this window switched: %APPDATA%\\WinRust\\lang.txt could not be written. Check the permissions of the %APPDATA%\\WinRust folder.",
                            ja: "このウィンドウだけが切り替わりました: %APPDATA%\\WinRust\\lang.txt に書き込めません。%APPDATA%\\WinRust フォルダーの権限を確認してください。",
                            pt: "Somente esta janela mudou: não foi possível gravar %APPDATA%\\WinRust\\lang.txt. Verifique as permissões da pasta %APPDATA%\\WinRust.",
                            zh: "只有这个窗口切换了：无法写入 %APPDATA%\\WinRust\\lang.txt。请检查 %APPDATA%\\WinRust 文件夹的权限。", es: "Solo cambió esta ventana: no se pudo escribir %APPDATA%\\WinRust\\lang.txt. Revisa los permisos de la carpeta %APPDATA%\\WinRust.", de: "Nur dieses Fenster wurde umgestellt: %APPDATA%\\WinRust\\lang.txt konnte nicht geschrieben werden. Prüfen Sie die Berechtigungen des Ordners %APPDATA%\\WinRust.", fr: "La langue n’a changé que dans cette fenêtre : impossible d’écrire %APPDATA%\\WinRust\\lang.txt. Vérifiez les autorisations du dossier %APPDATA%\\WinRust.", tr: "Yalnızca bu pencerenin dili değişti: %APPDATA%\\WinRust\\lang.txt yazılamadı. %APPDATA%\\WinRust klasörünün izinlerini denetleyin.", tw: "僅切換此視窗：無法寫入 %APPDATA%\\WinRust\\lang.txt。請檢查 %APPDATA%\\WinRust 資料夾的權限。", ko: "이 창에만 언어가 적용되었습니다. %APPDATA%\\WinRust\\lang.txt에 쓸 수 없습니다. %APPDATA%\\WinRust 폴더의 권한을 확인하세요.", uk: "Мову перемкнуто лише в цьому вікні: %APPDATA%\\WinRust\\lang.txt захищено від запису. Перевірте права на папку %APPDATA%\\WinRust."
                        )
                    }.to_string());
                }
            }
        }
        (Op::Region, _) => {
            let (items, cur) = region::choices();
            if cur != Some(i) {
                if region::choose(i) {
                    let name = items.get(i).cloned().unwrap_or_default();
                    note(tf!("Регион изменён: {name}. Запущенные программы могут заметить его после перезапуска.", "Region changed: {name}. Programs already running may notice it after they restart.", ja: "国または地域を変更しました: {name}。実行中のプログラムは再起動後に気付く場合があります。", pt: "País ou região alterado: {name}. Programas abertos podem notar após reiniciar.", zh: "地区已改为 {name}。已运行的程序可能重启后才注意到。", es: "País o región cambiado: {name}. Los programas abiertos pueden notarlo al reiniciar.", de: "Land oder Region geändert: {name}. Laufende Programme bemerken es ggf. erst nach ihrem Neustart.", fr: "Pays ou région modifié : {name}. Les programmes ouverts peuvent le remarquer après leur redémarrage.", tr: "Ülke veya bölge değişti: {name}. Çalışan programlar yeniden başlayınca fark edebilir.", tw: "地區已改為 {name}。已執行的程式可能重新啟動後才會注意到。", ko: "국가 또는 지역이 변경되었습니다: {name}. 실행 중인 프로그램은 다시 시작한 뒤 알아챌 수 있습니다.", uk: "Країну або регіон змінено: {name}. Запущені програми можуть помітити це після перезапуску."));
                } else {
                    note(t!("Не удалось изменить регион.", "Could not change the region.", ja: "国または地域を変更できませんでした。", pt: "Não foi possível alterar o país ou região.", zh: "无法更改地区。", es: "No se pudo cambiar el país o región.", de: "Land oder Region konnte nicht geändert werden.", fr: "Impossible de modifier le pays ou la région.", tr: "Ülke veya bölge değiştirilemedi.", tw: "無法更改地區。", ko: "국가 또는 지역을 변경할 수 없습니다.", uk: "Не вдалося змінити країну або регіон.").to_string());
                }
            }
        }
        (Op::Topology, _) => {
            if display::Topo::ALL.get(i).is_some_and(|&t| display::set_topology_to(t)) { confirm(); } else { refused(); }
        }
        (Op::OutDev | Op::InDev, _) => {
            match audio::devices(matches!(op, Op::InDev)).get(i) {
                Some(d) if !audio::set_default(&d.id) => {
                    note(t!("Не удалось сменить звуковое устройство", "Could not change the audio device", zh: "无法更改音频设备", tw: "無法變更音訊裝置").into());
                }
                _ => {}
            }
        }
        (Op::AppOut(pid), _) if !audio::app_out::choose(pid, i) => note(t!("Не удалось сменить устройство вывода программы.", "Could not change the app's output device.", ja: "アプリの出力デバイスを変更できませんでした。", pt: "Não foi possível mudar o dispositivo de saída do app.", zh: "无法更改该应用的输出设备。", es: "No se pudo cambiar el dispositivo de salida de la aplicación.", de: "Das Ausgabegerät der App konnte nicht geändert werden.", fr: "Impossible de changer le périphérique de sortie de l’application.", tr: "Uygulamanın çıkış aygıtı değiştirilemedi.", tw: "無法變更該應用程式的輸出裝置。", ko: "앱의 출력 장치를 변경할 수 없습니다.", uk: "Не вдалося змінити пристрій виводу програми.").to_string()),
        (Op::Night, _) if !ext::set_night(ext::NIGHT_STEPS.get(i).copied().unwrap_or(0)) => note(t!("Не удалось изменить ночной свет", "Could not change Night light", zh: "无法更改夜间模式", tw: "無法變更夜間模式").into()),
        (Op::Plan, _) => {
            if !power::set_plan(i) {
                note(t!("Не удалось сменить план питания", "Could not change the power plan", zh: "无法更改电源计划", tw: "無法變更電源計畫").into());
            }
            unsafe { refresh_page(hwnd) }; // the plan decides whether a power mode can be chosen
        }
        (Op::PowerMode, _) if !power_mode::choose(i) => note(t!("Не удалось изменить режим питания.", "Could not change the power mode.", ja: "電源モードを変更できませんでした。", pt: "Não foi possível alterar o modo de energia.", zh: "无法更改电源模式。", cs: "Režim napájení se nepodařilo změnit.", es: "No se pudo cambiar el modo de energía.", de: "Der Energiemodus konnte nicht geändert werden.", fr: "Impossible de changer le mode d’alimentation.", tr: "Güç modu değiştirilemedi.", tw: "無法變更電源模式。", ko: "전원 모드를 변경할 수 없습니다.", uk: "Не вдалося змінити режим живлення.").into()),
        (Op::Button { battery, actions }, _) if !actions.apply(battery, i) => note(t!("Не удалось изменить действие кнопки.", "Could not apply the button action.", ja: "ボタンの動作を適用できませんでした。", pt: "Não foi possível aplicar a ação do botão.", cs: "Akci tlačítka se nepodařilo použít.", es: "No se pudo aplicar la acción del botón.", de: "Die Tastenaktion konnte nicht angewendet werden.", tr: "Düğme eylemi uygulanamadı.", tw: "無法套用按鈕動作。", ko: "단추 동작을 적용할 수 없습니다.", zh: "无法应用按钮操作。", fr: "Impossible d’appliquer l’action du bouton.", uk: "Не вдалося змінити дію кнопки.").into()),
        (Op::SaverAt, _) if !power::set_saver_at(i) => note(t!("Не удалось изменить порог экономии энергии.", "Could not change the energy saver level.", ja: "省エネをオンにするバッテリー残量を変更できませんでした。", pt: "Não foi possível alterar o nível da economia de energia.", cs: "Úroveň pro spořič energie se nepodařilo změnit.", es: "No se pudo cambiar el nivel del modo ahorro.", de: "Der Akkustand für den Energiesparmodus konnte nicht geändert werden.", tr: "Enerji tasarrufu düzeyi değiştirilemedi.", tw: "無法變更省電模式的電量門檻。", ko: "에너지 절약 모드의 배터리 수준을 변경할 수 없습니다.", zh: "无法更改节能模式的电量阈值。", fr: "Impossible de modifier le seuil de l’économiseur d’énergie.", uk: "Не вдалося змінити рівень для енергозбереження.").into()),
        (Op::Screen, _) if !power::set_timeout(power::Timeout::Screen, i) => note(t!("Не удалось изменить время отключения экрана", "Could not change the screen-off time", zh: "无法更改息屏时间", tw: "無法變更螢幕關閉時間").into()),
        (Op::Sleep, _) if !power::set_timeout(power::Timeout::Sleep, i) => note(t!("Не удалось изменить время сна", "Could not change the sleep time", zh: "无法更改睡眠时间", tw: "無法變更睡眠時間").into()),
        (Op::SysOpt(id), _) => { if let Some(m) = rows::system_opts::apply_choice(id, i) { note(m); } }
        (Op::ServiceAct, _) => {
            if let Some(m) = rows::services::choose(i) { note(m); }
            unsafe { refresh_page(hwnd) }; // the service's state/start type line is read again
        }
        (Op::TaskAct, _) => {
            if let Some(m) = rows::tasks::choose(i) { note(m); }
            unsafe { refresh_page(hwnd) }; // the task's state line is read again
        }
        _ => {}
    }
}

pub(crate) unsafe fn open_pick(hwnd: HWND, op: Op, row: usize, at: RECT) {
    let Some((items, cur)) = choices(op) else { return };
    let top = cur.unwrap_or(0).saturating_sub(PICK_MAX / 2).min(items.len().saturating_sub(PICK_MAX));
    APP.with_borrow_mut(|a| a.pick = Some(Pick { op, row, at, items, cur, hover: cur, top, t0: std::time::Instant::now() }));
    if winrust_common::motion::enabled() {
        unsafe { SetTimer(hwnd, 4, frame::frame_interval_ms(frame::display_refresh_hz(hwnd)), None) };
    }
}

/// Where the open list sits (device px), how many items show, and whether it opens downward from its row.
pub(crate) fn pick_geom(a: &App, cw: i32, ch: i32) -> Option<(RECT, usize, bool)> {
    let pk = a.pick.as_ref()?;
    let p = |v: i32| (v as f64 * (a.dpi as f64 / 96.0)) as i32;
    let n = pk.items.len().min(PICK_MAX);
    let at = pk.at;
    let (w, h) = ((at.right - at.left).clamp(p(200).min(cw), p(330)), p(12 + PICK_ROW * n as i32));
    let left = at.right - w;
    let down = at.bottom + h + p(12) <= ch || at.top - h < p(12);
    let top = if down { at.bottom + p(4) } else { at.top - h - p(4) };
    Some((RECT { left, top, right: left + w, bottom: top + h }, n, down))
}

/// The list item under (x, y), as an index into its items.
pub(crate) fn pick_item(a: &App, cw: i32, ch: i32, x: i32, y: i32) -> Option<usize> {
    let (r, n, _) = pick_geom(a, cw, ch)?;
    let row = a.dpi * PICK_ROW / 96;
    let pad = a.dpi * 6 / 96;
    (x >= r.left && x < r.right && y >= r.top + pad && y < r.top + pad + row * n as i32).then(|| a.pick.as_ref().unwrap().top + ((y - r.top - pad) / row) as usize)
}
