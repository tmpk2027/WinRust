//! topbar: starting our other programs and media keys.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

/// The junk remover (purge, installed on request): lists what it would delete and asks for YES in its own elevated console.
/// Cached (30 s) so the keyboard hook never probes the file system on a chord; install/uninstall shows up within half a minute.
pub(crate) fn rtaskmgr_installed() -> bool {
    static CACHE: std::sync::Mutex<Option<(std::time::Instant, bool)>> = std::sync::Mutex::new(None);
    let mut c = CACHE.lock().unwrap();
    if let Some((at, v)) = *c { if at.elapsed() < std::time::Duration::from_secs(30) { return v; } }
    let v = winrust_common::install::component_path(r"rtaskmgr\rtaskmgr-win32.exe").is_file();
    *c = Some((std::time::Instant::now(), v));
    v
}

/// Installed-or-not for paint/hover/menu paths: resolved at most once per 5 s per component, so drawing
/// never stats the disk; an install/uninstall shows up within those 5 s, and click actions re-resolve fresh.
pub(crate) fn component_installed(rel: &'static str) -> bool {
    static CACHE: std::sync::Mutex<Vec<(&'static str, std::time::Instant, bool)>> = std::sync::Mutex::new(Vec::new());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(hit) = cache.iter().find(|(r, at, _)| *r == rel && at.elapsed() < std::time::Duration::from_secs(5)) {
        return hit.2;
    }
    let on = winrust_common::install::component_path(rel).is_file();
    cache.retain(|(r, ..)| *r != rel);
    cache.push((rel, std::time::Instant::now(), on));
    on
}

/// WinRust Settings' exe for hover/menu paths, cached like `component_installed`.
pub(crate) fn settings_exe_cached() -> Option<PathBuf> {
    static CACHE: std::sync::Mutex<Option<(std::time::Instant, Option<PathBuf>)>> = std::sync::Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, exe)) = &*cache {
        if at.elapsed() < std::time::Duration::from_secs(5) { return exe.clone(); }
    }
    let exe = Some(winrust_common::install::settings_exe()).filter(|p| p.is_file());
    *cache = Some((std::time::Instant::now(), exe.clone()));
    exe
}

pub(crate) fn purge_installed() -> bool {
    component_installed(r"purge\purge.exe")
}

pub(super) unsafe fn open_purge() {
    let exe = winrust_common::install::component_path(r"purge\purge.exe");
    if !exe.is_file() || !winrust_common::launch::elevated_args(&exe, &["--ask"]) {
        crate::island::toast(t!("Очистка не запущена: компонент не установлен или запрос прав отклонён", "Purge did not start: not installed, or the administrator request was declined", zh: "清理没有启动：组件未安装，或管理员权限请求被取消", tw: "清理沒有啟動：元件未安裝，或系統管理員權限請求被取消", uk: "Очищення не запущено: компонент не встановлено або запит прав відхилено"));
    }
}

/// A bar icon that stands for one single-instance program (the gear, the task-manager pill): like an app
/// button, a click while its window is in front minimizes it, a click while minimized or behind raises it,
/// and only a click with no window at all launches it. Launching unconditionally never minimized, because
/// the running instance's single-instance path just brings its window forward again. False only when the
/// launch itself failed, so the caller can fall back.
pub(crate) unsafe fn toggle_or_launch(exe: &std::path::Path) -> bool {
    let target = exe.to_string_lossy().to_lowercase();
    let fg = GetForegroundWindow();
    // the foreground window first (the button list can lag a window swap), then any button's window of the exe;
    // a shell window in front (the desktop shares an exe with its app's windows) is not that app in front
    let fg_is_app = !fg.is_null() && !is_shell_window(fg) && exe_of(fg) == target;
    let win = if fg_is_app {
        Some(fg)
    } else {
        BTNS.with_borrow(|b| b.iter().flat_map(|b| b.wins.iter().copied()).find(|&w| exe_of(w) == target))
    };
    match win {
        Some(w) => {
            let active = fg_is_app;
            toggle_window(w, fg, active && IsIconic(fg) == 0);
            true
        }
        None => i18n::launch::program(&exe.to_string_lossy()),
    }
}

/// The task manager: WinRust's own rtaskmgr when it is installed, else the stock one (a full path,
/// because Explorer does not search PATH for it). A widget pill's click lands here.
pub(super) unsafe fn open_task_manager() {
    let own = Some(winrust_common::install::component_path(r"rtaskmgr\rtaskmgr-win32.exe")).filter(|p| p.is_file());
    let stock = PathBuf::from(format!(r"{}\System32\taskmgr.exe", std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())));
    // Ctrl+Shift+Esc is eaten by the hook on the promise this opens something: a failed launch
    // of our own copy falls back to the stock one, and a double failure says so out loud.
    let opened = match own {
        Some(exe) => toggle_or_launch(&exe) || toggle_or_launch(&stock),
        None => toggle_or_launch(&stock),
    };
    if !opened {
        crate::island::toast(t!("Не удалось открыть диспетчер задач", "Could not open Task Manager", ja: "タスク マネージャーを開けませんでした", pt: "Não foi possível abrir o Gerenciador de Tarefas", zh: "任务管理器打不开，请重新安装 WinRust 后再试", es: "No se pudo abrir el Administrador de tareas", de: "Task-Manager konnte nicht geöffnet werden", fr: "Impossible d’ouvrir le Gestionnaire des tâches", tr: "Görev Yöneticisi açılamadı", tw: "工作管理員打不開，請重新安裝 WinRust 後再試", uk: "Не вдалося відкрити диспетчер завдань"));
    }
}

/// The app store: WinRust's own rust-store when it is installed, else Microsoft Store (the fallback
/// chosen over a note: the banner always opens a store). Not the mod store (`Act::Store` in fly).
pub(crate) unsafe fn open_app_store() {
    let own = Some(winrust_common::install::component_path(r"rust-store\rust-store.exe")).filter(|p| p.is_file());
    match own {
        Some(exe) => open(&wide(&exe.to_string_lossy())),
        None => open(&wide("ms-windows-store:")),
    }
}

/// WinRust Disk (wiztree) when it is installed, else This PC. The disk widget pill's click lands here.
pub(crate) unsafe fn open_disk_tool() {
    let own = Some(winrust_common::install::component_path(r"winrust-disk\wiztree.exe")).filter(|p| p.is_file());
    match own {
        // a pill like the task-manager one: click again while in front minimizes instead of relaunching
        Some(exe) => { toggle_or_launch(&exe); }
        None => open(&wide(winrust_common::THIS_PC)),
    }
}

pub(super) unsafe fn open_cleaner() {
    let exe = winrust_common::install::component_path(r"rtaskmgr\rs-du.exe");
    if !exe.is_file() || !winrust_common::launch::elevated_args(&exe, &["C:", "--clean", "--ask"]) {
        crate::island::toast(t!("Очистка диска не запущена: компонент не установлен или запрос прав отклонён", "Disk cleaner did not start: not installed, or the administrator request was declined", zh: "磁盘清理没有启动：组件未安装，或管理员权限请求被取消", tw: "磁碟清理沒有啟動：元件未安裝，或系統管理員權限請求被取消", uk: "Очищення диска не запущено: компонент не встановлено або запит прав відхилено"));
    }
}

pub(super) unsafe extern "system" fn find_launcher(h: HWND, lp: LPARAM) -> i32 {
    let mut cls = [0u16; 32];
    let n = GetClassNameW(h, cls.as_mut_ptr(), 32).max(0) as usize;
    if String::from_utf16_lossy(&cls[..n]) == "rs_launcher" {
        *(lp as *mut HWND) = h;
        return 0;
    }
    1
}

/// Asks the running rs-launcher to show itself by sending the message its Alt+Space hotkey produces.
/// Faking the key presses did not reliably reach it from this (elevated) process. false = it is not running.
pub(super) unsafe fn open_launcher() -> bool {
    let mut h: HWND = null_mut();
    EnumWindows(Some(find_launcher), &mut h as *mut _ as LPARAM);
    if h.is_null() {
        return false;
    }
    AllowSetForegroundWindow(u32::MAX); // else no focus, so no click-outside close (#292)
    PostMessageW(h, WM_HOTKEY, 1, (MOD_ALT | MOD_NOREPEAT) as isize | ((VK_SPACE as isize) << 16));
    true
}

/// Opens Windows Terminal when its app execution alias exists, falling back to PowerShell.
pub(crate) unsafe fn open_terminal() {
    let wt = std::env::var_os("LOCALAPPDATA")
        .map(|b| PathBuf::from(b).join(r"Microsoft\WindowsApps\wt.exe"))
        .filter(|p| std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir())); // an app alias: is_file() cannot follow it
    let target = match wt {
        Some(p) => p.to_string_lossy().into_owned(),
        None => std::env::var_os("SystemRoot")
            .map(|r| PathBuf::from(r).join(r"System32\WindowsPowerShell\v1.0\powershell.exe").to_string_lossy().into_owned())
            .unwrap_or_else(|| i18n::launch::system_program("powershell.exe")),
    };
    open(&wide(&target));
}

/// rs-launcher's card modes: the WM_HOTKEY ids of its own hotkeys.
pub(crate) const LAUNCHER_SEARCH: usize = 1;
pub(crate) const LAUNCHER_RUN: usize = 2;
pub(crate) const LAUNCHER_STORE: usize = 3;

/// Opens rs-launcher's card (`launcher_hwnd`) in a mode. The card must take the keyboard, or the typing goes to the window
/// below: its process may come to the front.
pub(crate) unsafe fn show_launcher(h: HWND, mode: usize) {
    crate::run::allow_fg(h);
    PostMessageW(h, WM_HOTKEY, mode, 0);
}

/// Right-click menu of the Start button (Win+X): opens at screen x `cx`.
pub(super) unsafe fn start_menu(cx: i32) {
    let (mut items, mut targets, mut letters) = (Vec::new(), Vec::new(), Vec::new());
    let hibernate = winrust_common::power::can_hibernate();
    let update = crate::mac() && crate::mac::update_waits(); // a Windows update waits for the restart (the macOS style)
    for ((i, (ru, en, ja, pt, zh, to)), k) in WINX_TOOLS.iter().chain(WINX_POWER.iter()).enumerate().zip(WINX_KEYS) {
        if *to == "!hibernate" && !hibernate {
            continue; // switched off in Windows: the item would do nothing (#458)
        }
        let it = match *to {
            "!restart" if update => fly::MItem::new(t!("Обновить и перезагрузить", "Update and restart", tw: "更新並重新啟動", zh: "更新并重启", es: "Actualizar y reiniciar", uk: "Оновити та перезавантажити", fr: "Mettre à jour et redémarrer", de: "Aktualisieren und neu starten", tr: "Güncelle ve yeniden başlat")),
            "!shutdown" if update => fly::MItem::new(t!("Обновить и выключить", "Update and shut down", tw: "更新並關機", zh: "更新并关机", es: "Actualizar y apagar", uk: "Оновити та завершити роботу", fr: "Mettre à jour et arrêter", de: "Aktualisieren und herunterfahren", tr: "Güncelle ve kapat")),
            _ => fly::MItem::new(winrust_common::tables::extra(en, t!(*ru, *en, ja: *ja, pt: *pt, zh: *zh))),
        };
        items.push(if i == WINX_TOOLS.len() { it.sep() } else { it });
        targets.push(*to);
        letters.push(k);
    }
    let head = (null_mut(), "\u{E700}", t!("Пуск", "Start", ja: "開始", pt: "Iniciar", zh: "启动", es: "Iniciar", fr: "Démarrer", tr: "Başlat", tw: "開始", uk: "Пуск").to_string(), String::new());
    fly::menu(cx, Some(head), items, move |i| {
        let Some(&to) = targets.get(i) else { return };
        let quiet = |c: &mut Command| { let _ = c.creation_flags(NO_WINDOW).spawn(); };
        match to {
            "!term" => open_terminal(),
            "!run" => run_box(),
            "!desktop" => winrust_common::desktop::toggle(),
            "!taskview" => keys(&[VK_LWIN, VK_TAB]), // virtual desktops (#83)
            "!lock" => if ask_power(0) { quiet(Command::new(i18n::launch::system_program("rundll32.exe")).args(["user32.dll,LockWorkStation"])) },
            "!sleep" => if ask_power(1) { fly::sleep_now() },
            "!hibernate" => if ask_power(4) { quiet(Command::new(i18n::launch::system_program("shutdown")).arg("/h")) },
            "!restart" => if ask_power(2) && !(update && crate::mac::power_with_update(true)) { quiet(Command::new(i18n::launch::system_program("shutdown")).args(winrust_common::power::Action::Restart.shutdown_args().unwrap_or(&["/r", "/t", "0"]))) },
            "!shutdown" => if ask_power(3) && !(update && crate::mac::power_with_update(false)) { quiet(Command::new(i18n::launch::system_program("shutdown")).args(winrust_common::power::Action::ShutDown.shutdown_args().unwrap_or(&["/s", "/t", "0"]))) },
            _ => open(&wide(to)),
        }
    });
    fly::menu_keys(letters);
}

pub(super) unsafe fn open_file_manager(exe: &std::path::Path, new_window: bool) {
    AllowSetForegroundWindow(u32::MAX);
    i18n::files::Target::Default.launch(exe, new_window);
}

/// Extracts the `APPCOMMAND_*` code from a `WM_APPCOMMAND` / `HSHELL_APPCOMMAND` `lParam`.
pub(super) fn appcommand_of(lp: LPARAM) -> u32 {
    (((lp as usize >> 16) & 0xFFFF) & !(FAPPCOMMAND_MASK as usize)) as u32
}

/// Dispatches shell-level media and launch `APPCOMMAND_*` keys when Explorer is not running (#572).
pub(super) unsafe fn handle_appcommand(hwnd: HWND, cmd: u32) -> bool {
    match cmd {
        APPCOMMAND_VOLUME_UP => { crate::popups::request_vol_osd(); PostMessageW(hwnd, VOLKEY, 0, 0); true }
        APPCOMMAND_VOLUME_DOWN => { crate::popups::request_vol_osd(); PostMessageW(hwnd, VOLKEY, 1, 0); true }
        APPCOMMAND_VOLUME_MUTE => { crate::popups::request_vol_osd(); PostMessageW(hwnd, VOLKEY, 2, 0); true }
        APPCOMMAND_MEDIA_PREVIOUSTRACK => { quick::media(0); true }
        APPCOMMAND_MEDIA_PLAY_PAUSE => { quick::media(1); true }
        APPCOMMAND_MEDIA_NEXTTRACK => { quick::media(2); true }
        APPCOMMAND_MEDIA_STOP => { quick::media(3); true }
        APPCOMMAND_MEDIA_PLAY => { quick::media(4); true }
        APPCOMMAND_MEDIA_PAUSE => { quick::media(5); true }
        APPCOMMAND_LAUNCH_APP2 => { open(&wide("calc.exe")); true }
        APPCOMMAND_LAUNCH_APP1 => { open(&wide(winrust_common::THIS_PC)); true }
        APPCOMMAND_LAUNCH_MAIL => { open(&wide("mailto:")); true }
        APPCOMMAND_BROWSER_SEARCH => open_launcher(),
        _ => false,
    }
}
