//! topbar: primary bar click dispatch.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

pub(crate) unsafe fn click(h: i32, left: bool, mid: bool) {
    liquid::note(&format!("click {h} left {left}"));
    // the gear and the widget pills toggle a window like app buttons do, so their left clicks keep the
    // pending-toggle record that makes rapid clicks alternate minimize/restore
    if (h <= 0 && !(left && (matches!(h, GEAR | WIDGET | CPU_METER) || crate::widgets::is_life_pill(h)))) || !left || mid {
        clear_toggle();
    }
    match h {
        // the wide pill is a search field itself: typing goes into it, the results open over it (#228)
        SEARCH if left && lead_keys().iter().filter(|&&k| k == SEARCH).count() > 1 => {
            fly::toggle(fly::Kind::Start);
            let bar = BAR.load(Relaxed) as HWND;
            let (mut r, mut c): (RECT, RECT) = (zeroed(), zeroed());
            GetWindowRect(bar, &mut r);
            GetClientRect(bar, &mut c);
            if fly::is_open(fly::Kind::Start) {
                if let Some(x) = layout(c.right).lead_pos(SEARCH) {
                    fly::move_over_pill(r.left + x);
                }
            }
        }
        SEARCH if left => {
            // our search (rs-launcher listens for Alt+Space); without it the Start panel's own search
            let exe = Some(winrust_common::install::component_path(r"rs-search\rs-launcher.exe")).filter(|p| p.is_file());
            if let Some(exe) = exe {
                if !open_launcher() {
                    // killed: restart it; faked Alt+Space opens the window menu (#291)
                    let _ = i18n::launch::program(&exe.to_string_lossy());
                    fly::toggle(fly::Kind::Start);
                }
            } else {
                fly::toggle(fly::Kind::Start);
            }
        }
        SEARCH if !left && !mid => fly::toggle_click(fly::Kind::Start), // right click: Start, not a dead field
        // virtual desktops (#83). Task View lives in explorer's shell: without it Win+Tab does nothing (#120), so the button
        // opens our window grid instead (the Alt+Tab one: click a card, arrows + Enter, Esc or the button again closes)
        TASKVIEW if left && !find_other("Shell_TrayWnd").is_null() => keys(&[VK_LWIN, VK_TAB]),
        // right click: the virtual desktops (#367). Windows' own shortcuts for them need Explorer, like Win+Tab above
        TASKVIEW if !left && !mid && !find_other("Shell_TrayWnd").is_null() => desktops_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), TASKVIEW)),
        TASKVIEW if left || (!mid && find_other("Shell_TrayWnd").is_null()) => toggle_task_grid(), // right click without Explorer: the grid, not a dead button
        // left: the language picker; right: straight to the next one (Win+Space is explorer's, gone under rs-shell)
        LANG if left => lang_menu(BAR.load(Relaxed) as HWND),
        LANG if mid => next_lang(BAR.load(Relaxed) as HWND, false),
        LANG => { // right click: a menu, not a surprise language switch
            let items = vec![fly::MItem::new(t!("Следующий язык", "Next language", zh: "下一个语言", tw: "下一個語言")), fly::MItem::new(t!("Выбрать язык…", "Choose language…", zh: "选择语言…", tw: "選擇語言…")), fly::MItem::new(t!("Параметры языка в Windows…", "Language settings in Windows…", zh: "Windows 语言设置…", tw: "Windows 語言設定…"))];
            fly::menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), LANG), None, items, |i| match i { 0 => unsafe { next_lang(BAR.load(Relaxed) as HWND, false) }, 1 => unsafe { lang_menu(BAR.load(Relaxed) as HWND) }, _ => { winrust_common::settings::open_native("ms-settings:regionlanguage"); } });
        }
        WIFI_I if left => fly::toggle_click(fly::Kind::Quick),
        // right click: a real menu, like Windows' own — the connection in use (by the default route,
        // so a cable in use is named even on a machine with Wi-Fi hardware), its Properties (that
        // adapter expanded in rust-settings, by GUID), Network settings, and the troubleshooters
        WIFI_I => {
            let route = default_route_adapter();
            let (_, panel, properties) = net_menu(route.as_ref().map(|a| a.wifi), quick::has_wifi());
            let current = match &route {
                Some(a) => {
                    let name = if a.name.is_empty() { if a.wifi { "Wi-Fi".to_string() } else { t!("Ethernet", "Ethernet", zh: "以太网", tw: "乙太網路", ja: "イーサネット", pt: "Ethernet", cs: "Ethernet", es: "Ethernet", de: "Ethernet", fr: "Ethernet", tr: "Ethernet", ko: "이더넷", uk: "Ethernet").into() } } else { a.name.clone() };
                    tf!("Текущее подключение: {name}", "Current connection: {name}", ja: "現在の接続: {name}", pt: "Conexão atual: {name}", zh: "当前连接：{name}", es: "Conexión actual: {name}", de: "Aktuelle Verbindung: {name}", fr: "Connexion actuelle : {name}", tr: "Geçerli bağlantı: {name}", tw: "目前連線：{name}", uk: "Поточне підключення: {name}")
                }
                None => t!("Текущее подключение: нет", "Current connection: none", ja: "現在の接続: なし", pt: "Conexão atual: nenhuma", zh: "当前连接：未连接", es: "Conexión actual: ninguna", de: "Aktuelle Verbindung: keine", fr: "Connexion actuelle : aucune", tr: "Geçerli bağlantı: yok", tw: "目前連線：未連線", uk: "Поточне підключення: немає").into(),
            };
            let items = vec![
                fly::MItem::new(current),
                // no connection: there is no current adapter to expand, so Properties is greyed and
                // says so instead of opening the page and expanding nothing
                fly::MItem::new(if properties { t!("Свойства", "Properties", ja: "プロパティ", pt: "Propriedades", zh: "属性", es: "Propiedades", de: "Eigenschaften", fr: "Propriétés", tr: "Özellikler", tw: "內容", uk: "Властивості") } else { t!("Свойства: нет текущего адаптера", "Properties: no current adapter", ja: "プロパティ: 現在のアダプターがありません", pt: "Propriedades: sem adaptador atual", zh: "属性（无当前连接的网卡）", es: "Propiedades: sin adaptador actual", de: "Eigenschaften: kein aktueller Adapter", fr: "Propriétés : aucune carte actuelle", tr: "Özellikler: geçerli bağdaştırıcı yok", tw: "內容（無目前連線的網路介面卡）", uk: "Властивості: немає поточного адаптера") }).disabled(!properties),
                fly::MItem::new(t!("Параметры сети", "Network settings", ja: "ネットワーク設定", pt: "Configurações de rede", zh: "网络设置", es: "Configuración de red", de: "Netzwerkeinstellungen", fr: "Paramètres réseau", tr: "Ağ ayarları", tw: "網路設定", uk: "Параметри мережі")),
                fly::MItem::new(t!("Устранение неполадок", "Troubleshoot", ja: "トラブルシューティング", pt: "Solução de problemas", zh: "疑难解答", es: "Solucionar problemas", de: "Problembehandlung", fr: "Dépannage", tr: "Sorun giderme", tw: "疑難排解", uk: "Усунення неполадок")),
            ];
            let guid = route.map(|a| a.guid);
            fly::menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), WIFI_I), None, items, move |i| match i {
                0 => match panel {
                    NetPanel::Wifi => fly::toggle_click(fly::Kind::Wifi),
                    NetPanel::NetworkPage => winrust_common::settings::open("ms-settings:network"),
                },
                1 => winrust_common::settings::open_network_properties(guid.as_deref(), None),
                2 => winrust_common::settings::open("ms-settings:network"),
                _ => winrust_common::settings::open_native("ms-settings:troubleshoot"),
            });
        }
        VOL_I if !left => {
            fly::close_now();
            if mid {
                fly::output_menu(false);
            } else {
                fly::speaker_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), VOL_I));
            }
        }
        DEV_I if !left && !mid => { // right click: Bluetooth menu, not just the panel again
            let items = vec![fly::MItem::new(t!("Устройства Bluetooth", "Bluetooth devices", zh: "蓝牙设备", tw: "藍牙裝置")), fly::MItem::new(t!("Параметры Bluetooth…", "Bluetooth settings…", zh: "蓝牙设置…", tw: "藍牙設定…"))];
            fly::menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), DEV_I), None, items, |i| if i == 0 { fly::toggle_click(fly::Kind::Bt) } else { winrust_common::settings::open("ms-settings:bluetooth"); });
        }
        BAT_I if !left && !mid => { // right click: battery menu (was: the quick panel again)
            let items = vec![fly::MItem::new(t!("Питание и батарея…", "Power & battery…", zh: "电源和电池…", tw: "電源和電池…")), fly::MItem::new(t!("Использование батареи по приложениям…", "Battery usage by app…", zh: "按应用查看电池用量…", tw: "依應用程式查看電池用量…"))];
            fly::menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), BAT_I), None, items, |i| if i == 0 { winrust_common::settings::open("ms-settings:powersleep"); } else { winrust_common::settings::open_native("ms-settings:batterysaver-usagedetails"); });
        }
        USB_I => {
            let items = vec![
                fly::MItem::new(t!("Безопасное извлечение устройств…", "Safely remove hardware…", ja: "ハードウェアの安全な取り外し…", pt: "Remover hardware com segurança…", zh: "安全退出设备…", es: "Quitar hardware de forma segura…", de: "Hardware sicher entfernen…", fr: "Retirer le périphérique en toute sécurité…", tr: "Donanımı güvenle kaldır…", tw: "安全退出裝置…", uk: "Безпечне видалення обладнання…")),
                fly::MItem::new(t!("Открыть «Этот компьютер»", "Open This PC", ja: "PC を開く", pt: "Abrir Este Computador", zh: "打开“此电脑”", es: "Abrir Este equipo", de: "Dieser PC öffnen", fr: "Ouvrir Ce PC", tr: "Bu Bilgisayar'ı aç", tw: "開啟「本機」", uk: "Відкрити «Цей комп'ютер»")),
            ];
            fly::menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), USB_I), None, items, |i| {
                if i == 0 {
                    buttons::open_safe_eject();
                } else {
                    open(&wide("shell:MyComputerFolder"));
                }
            });
        }
        VOL_I | BAT_I => fly::toggle_click(fly::Kind::Quick),
        DEV_I => fly::toggle_click(fly::Kind::Bt),
        WIDGET | CPU_METER if left => open_task_manager(), // a CPU / RAM / network pill: straight to the task manager
        crate::widgets::DISK if left => open_disk_tool(), // the disk pill: WinRust Disk, else This PC
        crate::widgets::WEATHER => crate::widgets::weather_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), crate::widgets::WEATHER)),
        crate::widgets::TODO => crate::widgets::todo_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), crate::widgets::TODO)),
        crate::widgets::NOTE => crate::widgets::note_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), crate::widgets::NOTE)),
        crate::widgets::MUSIC => crate::widgets::music_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), crate::widgets::MUSIC)),
        crate::widgets::CAPSULE if left => crate::widgets::set_capsule(false), // one click unfolds every desk widget
        crate::widgets::CAPSULE => crate::widgets::todo_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), crate::widgets::CAPSULE)),
        crate::widgets::DAY if left => fly::toggle_click(fly::Kind::Cal),
        crate::widgets::COUNTDOWN if left => crate::widgets::open_countdown_file(),
        crate::widgets::AIQUOTA if left => crate::widgets::open_island_file(0),
        crate::widgets::GITHUB if left => crate::widgets::open_island_file(1),
        crate::widgets::SCREENTIME if left => crate::widgets::open_island_file(2),
        crate::widgets::WALLPAPER if left => crate::widgets::cycle_wallpaper(),
        crate::widgets::GMAIL if left => crate::widgets::open_extra_file(0),
        crate::widgets::METALS if left => crate::widgets::open_extra_file(1),
        crate::widgets::HOME if left => crate::widgets::open_extra_file(2),
        crate::widgets::NOTION if left => crate::widgets::open_extra_file(3),
        crate::widgets::CATALOG if left => crate::widgets::open_extra_file(4),
        CLOCK | BELL if left => fly::toggle_click(fly::Kind::Cal), // the notifications are under the calendar
        CLOCK | BELL => clock_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), CLOCK)), // right click: date and time and notifications (#126)
        SHOWDESK => winrust_common::desktop::toggle(), // right click too: no dead button
        POW_R | POW_S | POW_H if left => power_click(h),
        POW_R | POW_S | POW_H => restart_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), h)), // right click on any power button: the power menu
        KEYB => fly::touch_keyboard(), // right click too: no dead button
        TRASH if left => { open(&wide("shell:RecycleBinFolder")); }
        TRASH => {
            let items = vec![fly::MItem::new(t!("Очистить корзину", "Empty Recycle Bin", ja: "ごみ箱を空にする", pt: "Esvaziar Lixeira", zh: "清空回收站", es: "Vaciar la Papelera", de: "Papierkorb leeren", fr: "Vider la Corbeille", tr: "Geri Dönüşüm Kutusunu boşalt", tw: "清理資源回收筒", ko: "휴지통 비우기", uk: "Очистити Кошик"))];
            fly::menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), TRASH), None, items, |_| {
                // Windows asks before it deletes; its own thread, a big bin takes a while
                crate::shared::spawn(|| _ = unsafe { windows_sys::Win32::UI::Shell::SHEmptyRecycleBinW(null_mut(), null(), 0) });
            });
        }
        // WinRust Settings, as asked (#852); the bar's own settings are on right-click. Without it: the bar's.
        TOOLS if left => fly::toggle_click(fly::Kind::Tools),
        TOOLS => fly::toggle_click(fly::Kind::Tools), // right click too: no dead button
        // left click toggles like an app button: in front -> minimize, minimized/behind -> raise, none -> open
        GEAR if left => match winrust_settings().map(|exe| toggle_or_launch(&exe)) {
            Some(true) => {}
            _ => bar_settings(),
        },
        GEAR => match winrust_settings().map(|exe| i18n::launch::program(&exe.to_string_lossy())) {
            Some(true) => {}
            _ => bar_settings(),
        },
        TAPP..=-900 => {
            let slot = (h - TAPP) as usize;
            if slot == 0 {
                if left {
                    fly_toggle();
                } else if !mid {
                    choose_shown(); // right-click / two-finger tap: manage which icons stay on the bar
                }
            } else if mid || (left && GetAsyncKeyState(VK_CONTROL as i32) < 0) {
                if let Some(k) = bar_idx().get(slot - 1).and_then(|&i| TAPPS.with_borrow(|t| t.get(i).map(|x| x.key.clone()))) {
                    toggle_shown(&k); // back into the flyout
                    fly_refresh();
                }
            } else {
                let ti = bar_idx().get(slot - 1).and_then(|&i| TAPPS.with_borrow(|t| t.get(i).map(|x| (x.hwnd, x.uid, x.cb, x.ver))));
                ti.into_iter().for_each(|ti| tray_click(ti, left));
            }
        }
        0 if left => if !start_program::open_chosen() { fly::toggle_click(fly::Kind::Start) },
        0 => start_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), 0)),
        1.. => {
            if mid && crate::mid_click() == 2 { return; }
            if mid && crate::mid_click() == 1 {
                if let Some(button) = button_key(h) {
                    launch_instance(button);
                }
                return;
            }
            let (wins, pin) = BTNS.with_borrow(|b| b.get(h as usize).map(|b| (b.wins.clone(), b.pin))).unwrap_or_default();
            match (wins.first(), left) {
                // not running: launch the pinned app (a Store app may have updated since the pins were loaded)
                (None, true) => {
                    clear_toggle();
                    let launch = PINS.with_borrow_mut(|pins| pin.and_then(|i| pins.get_mut(i)).map(|p| {
                        if !p.file_manager {
                            p.target = fix_msix_pin(&p.lnk, &p.target).unwrap_or(std::mem::take(&mut p.target));
                        }
                        (p.file_manager, p.lnk.clone(), p.target.clone())
                    }));
                    if let Some((manager, lnk, target)) = launch {
                        // Muelle's shortcuts folder: a pinned folder opens as a menu of its contents
                        if !manager && std::path::Path::new(&target).is_dir() {
                            let mut entries: Vec<std::path::PathBuf> = std::fs::read_dir(&target)
                                .map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
                            entries.sort_by_key(|p| p.file_name().unwrap_or_default().to_string_lossy().to_lowercase());
                            entries.truncate(30);
                            if !entries.is_empty() {
                                let items = entries.iter().map(|p| {
                                    let name = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                                    fly::MItem::new(name)
                                }).collect();
                                let bar = BAR.load(Relaxed) as HWND;
                                fly::menu(tip_cx(&bar_layout(bar), h), None, items, move |i| {
                                    if let Some(p) = entries.get(i) { open(&wide(&p.to_string_lossy())); }
                                });
                                return;
                            }
                        }
                        if mac_dock() {
                            // the Mac's launch bounce, until the app's window shows up
                            if let Some(p) = pin {
                                mac::bounce(-(p as isize) - 1, false);
                            }
                        }
                        if manager {
                            if let Some(exe) = file_manager::replacement() { open_file_manager(&exe, false); }
                        } else {
                            // a hidden main window is restored for apps that do not live in the tray (#1193); an app with
                            // a tray icon, a hidden helper or a Chromium/CEF frame is launched through its shortcut so it
                            // restores its own real window (#1787, #1405, #1607). Exception (#1948): when the hidden window
                            // is that tray app's real main window it is shown directly, because launching only forwards to
                            // the hidden instance and shows nothing.
                            let hidden = hidden_window_of(&target);
                            let tray = app_has_tray_icon(&target, 0);
                            if hidden_pin_action(hidden.is_some(), tray, hidden.is_some_and(|(_, tray_main)| tray_main)) == PinAction::ShowHidden {
                                if let Some((w, _)) = hidden {
                                    let cmd = if IsIconic(w) != 0 { SW_RESTORE } else { SW_SHOW };
                                    ShowWindowAsync(w, cmd); // never wait for a busy app on the bar's thread
                                    bring(w);
                                }
                            } else {
                                open(&lnk);
                            }
                        }
                    }
                }
                (Some(&w), false) => close_window(w), // right / middle click
                // several windows of one app: pick which one (the same list the right-click menu opens with)
                (Some(_), true) if wins.len() > 1 => {
                    clear_toggle();
                    // Muelle: clicking the app already in front minimizes it, grouped or not
                    let fg = GetForegroundWindow();
                    if wins.contains(&fg) && IsIconic(fg) == 0 && opt(Opt::GroupClick) == 0 {
                        toggle_window(fg, fg, true);
                    } else if !click_group(&wins) {
                        let bar = BAR.load(Relaxed) as HWND;
                        if opt(Opt::MenuClick) != 0 || !thumbs::show_preview(h, tip_cx(&bar_layout(bar), h)) {
                            app_menu(bar, h); // (#358)
                        }
                    }
                }
                (Some(&w), true) => {
                    // like the Windows taskbar: the active app's button minimizes it, a minimized one restores, any other raises
                    let fg = GetForegroundWindow();
                    // the button's cached list can miss a window the app made or swapped while in front (#2211):
                    // when it does, ask whether the foreground window is still the button's app by identity
                    let active = wins.contains(&fg) || (!fg.is_null() && same_app_window(fg, w));
                    toggle_window(w, fg, active && IsIconic(fg) == 0);
                }
                _ => {}
            }
        }
        _ => {}
    }
}

/// Whether `fg` is a window of the app the button's `w` stands for (#2211): the same executable and, when a
/// host process needs it to tell hosted apps apart, the same AppUserModelID — the rule the buttons group by
/// (`grouping::same_app`). Read fresh rather than from the button's cached list, which is what can lag.
unsafe fn same_app_window(fg: HWND, w: HWND) -> bool {
    // never the desktop: it shares rust-explorer's exe with the folder window, so identity alone
    // read "the app is in front" with the desktop in front and the click minimized the desktop
    !is_shell_window(fg) && grouping::same_app(&exe_of(fg), &win_meta(fg).0, &exe_of(w), &win_meta(w).0)
}
