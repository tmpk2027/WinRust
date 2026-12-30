//! Starting jobs, installing and the confirmation dialog.
use super::*;

/// What a confirmed dialog runs.
#[derive(Clone, Copy)]
pub(crate) enum Act {
    InstallAll,
    Rollback,
    UpdatePicked,
}
pub(crate) struct Dialog {
    pub(crate) title: String,
    pub(crate) text: String,
    pub(crate) ok: String,
    pub(crate) danger: bool,
    pub(crate) act: Act,
}
thread_local! { pub(crate) static DIALOG: std::cell::RefCell<Option<Dialog>> = const { std::cell::RefCell::new(None) }; }

/// One UAC prompt, only on the System-wide click: the elevated copy re-installs the installed components,
/// which does the system-wide takeovers and legacy cleanup the per-user install left optional. Cleanup tools
/// are excluded: debloat/purge ask for admin themselves when their system items run.
pub(crate) fn admin_finish() {
    // `update all` re-installs every installed bulk component (clean_old first: legacy administrator
    // leftovers go too) and skips debloat/purge, which ask for admin themselves. Plain `install` would
    // skip already-installed components and do none of the system-wide parts.
    let ok = env::current_exe().is_ok_and(|e| winrust_common::launch::elevated_args(&e, &["update", "all"]));
    *MSG.lock().unwrap() = if ok {
            (t!("Запрошено подтверждение администратора: системные замены выполнит окно установщика.", "Administrator confirmation requested: the installer window will do the system-wide parts.", ja: "管理者の確認をリクエストしました。システム部分はインストーラーウィンドウが実行します。", pt: "Confirmação de administrador solicitada: a janela do instalador fará as partes do sistema.", zh: "已请求管理员确认：系统级接管会在弹出的安装窗口里完成。", es: "Confirmación de administrador solicitada: la ventana del instalador hará las partes del sistema.", de: "Administratorbestätigung angefordert: Das Installationsfenster erledigt die Systemteile.", fr: "Confirmation administrateur demandée : la fenêtre d’installation fera les parties système.", tr: "Yönetici onayı istendi: sistem parçalarını kurulum penceresi yapacak.", tw: "已請求系統管理員確認：系統級接管會在彈出的安裝視窗裡完成。", ko: "관리자 확인을 요청했습니다. 시스템 부분은 설치 창에서 수행됩니다.", uk: "Запитано підтвердження адміністратора: системні частини виконає вікно інсталятора.").into(), true)
        } else {
            (t!("Подтверждение администратора отклонено: обычная установка продолжает работать, системные замены не выполнены.", "Administrator confirmation declined: the normal install keeps working, system-wide parts were not done.", ja: "管理者の確認が拒否されました。通常インストールはそのまま動作し、システム部分は未実行です。", pt: "Confirmação de administrador recusada: a instalação normal continua funcionando, as partes do sistema não foram feitas.", zh: "管理员确认被取消：普通用户版照常可用，系统级接管没有做。", es: "Confirmación de administrador rechazada: la instalación normal sigue funcionando, las partes del sistema no se hicieron.", de: "Administratorbestätigung abgelehnt: Die normale Installation läuft weiter, Systemteile wurden nicht ausgeführt.", fr: "Confirmation administrateur refusée : l’installation normale continue, les parties système n’ont pas été faites.", tr: "Yönetici onayı reddedildi: normal kurulum çalışmaya devam eder, sistem parçaları yapılmadı.", tw: "系統管理員確認被取消：普通使用者版照常可用，系統級接管沒有做。", ko: "관리자 확인이 거부되었습니다. 일반 설치는 계속 작동하며 시스템 부분은 수행되지 않았습니다.", uk: "Підтвердження адміністратора відхилено: звичайне встановлення працює далі, системні частини не виконано.").into(), false)
    };
}

pub(crate) fn start(hwnd: HWND, which: usize, job: impl FnOnce() -> Result<String, String> + Send + 'static) {
    JOB.store(which, Relaxed);
    CANCEL.store(false, Relaxed);
    *JOB_SINCE.lock().unwrap() = Some(std::time::Instant::now());
    BUSY.store(true, Relaxed);
    REMOVING_ALL.set(which == PLUGINS.len());
    RESULTS.lock().unwrap().clear();
    SHOW_DEFAULT.set(None);
    MSG.lock().unwrap().0.clear();
    HOVER.set(None);
    PAGE.set(2);
    unsafe {
        SetTimer(hwnd, 1, 40, None); // the progress page animates while it waits
        InvalidateRect(hwnd, null(), 0);
    }
    let h = hwnd as isize;
    thread::spawn(move || {
    *MSG.lock().unwrap() = match job() {
            Ok(m) => (m, true),
            Err(e) => (tf!("Ошибка: {e}", "Error: {e}", ja: "エラー: {e}", pt: "Erro: {e}", zh: "错误：{e}", es: "Error: {e}", de: "Fehler: {e}", fr: "Erreur : {e}", tr: "Hata: {e}", tw: "錯誤：{e}", uk: "Помилка: {e}"), false),
        };
        refresh();
        BUSY.store(false, Relaxed);
        unsafe { PostMessageW(h as HWND, WM_DONE, 0, 0) };
    });
}

/// The switch in the search's settings. Off the UI thread: with the search installed, services and the launcher change at once.
pub(crate) fn switch_windows_search(hwnd: HWND) {
    if BUSY.swap(true, Relaxed) {
        return;
    }
    let h = hwnd as isize;
    thread::spawn(move || {
    *MSG.lock().unwrap() = match set_keep_windows_search(!keep_windows_search()) {
            Ok(()) => (String::new(), true),
            Err(e) => (tf!("Ошибка: {e}", "Error: {e}", ja: "エラー: {e}", pt: "Erro: {e}", zh: "错误：{e}", es: "Error: {e}", de: "Fehler: {e}", fr: "Erreur : {e}", tr: "Hata: {e}", tw: "錯誤：{e}", uk: "Помилка: {e}"), false),
        };
        BUSY.store(false, Relaxed);
        unsafe { InvalidateRect(h as HWND, null(), 0) };
    });
}

/// The job ended (WM_DONE): the done page.
pub(crate) unsafe fn finished(hwnd: HWND) {
    KillTimer(hwnd, 1);
    PAGE.set(3);
    InvalidateRect(hwnd, null(), 0);
}

/// The desktop's job: removes what was unticked, installs what was ticked, nothing else. A failed step does not
/// stop the others; the failures are listed at the end. `h` = window to repaint between steps.
pub(crate) fn apply(h: isize) -> Result<String, String> {
    let (rm, add) = diff();
    // Every install is a fresh install: residue of the components about to be installed
    // (half-removed folders, tasks, registry takeovers) is cleaned whole first, settings
    // and personal files kept. Extras (debloat/purge) are not cleaned this way: installing
    // them means applying them, and a clean would undo/re-apply them.
    let bulk_add: Vec<usize> = add.iter().copied().filter(|&i| PLUGINS[i].bulk).collect();
    if !bulk_add.is_empty() {
        clean_old(&bulk_add, false)?;
    }
    // diff() lists removals in reverse install order already: rust-explorer before topbar, else rs-shell restarts the bar or starts an Explorer that never becomes the shell (#324)
    apply_steps(h, rm.iter().map(|&i| (i, false)).chain(add.iter().map(|&i| (i, true))).collect(), false)
}

pub(crate) fn apply_steps(h: isize, steps: Vec<(usize, bool)>, update: bool) -> Result<String, String> {
    *STEPS.lock().unwrap() = steps.clone();
    let (mut added, mut removed, mut failed, mut warned) = (Vec::new(), Vec::new(), Vec::new(), false);
    for (i, install) in steps {
        if CANCEL.load(Relaxed) {
            failed.push(t!("отменено пользователем: остальные компоненты не тронуты", "cancelled by the user: the remaining components were left alone", zh: "用户已取消：后面的组件没有动", tw: "使用者已取消：後面的元件沒有動").into());
            break;
        }
        JOB.store(i, Relaxed);
        log(&format!("step: {} {}", if install { "install" } else { "remove" }, PLUGINS[i].name));
        unsafe { InvalidateRect(h as HWND, null(), 0) };
        let r = if install { install_plugin(i) } else { uninstall_plugin(i) };
        match r {
            Ok(_) => {
                warned |= !WARN.lock().unwrap().is_empty(); // each step clears the list first
                if install { added.push(PLUGINS[i].title.get()) } else { removed.push(PLUGINS[i].title.get()) }
                RESULTS.lock().unwrap().push((i, install, None));
            }
            Err(e) => {
                failed.push(format!("{}: {e}", PLUGINS[i].title.get()));
                RESULTS.lock().unwrap().push((i, install, Some(e)));
            }
        }
        refresh();
    }
    STEPS.lock().unwrap().clear();
    let mut done = vec![];
    if !added.is_empty() {
        done.push(format!("{} {}", if update { t!("Обновлено:", "Updated:", ja: "更新:", pt: "Atualizados:", zh: "已更新：", es: "Actualizado:", de: "Aktualisiert:", fr: "Mis à jour :", tr: "Güncellendi:", tw: "已更新：", uk: "Оновлено:") } else { t!("Установлено:", "Installed:", ja: "インストール:", pt: "Instalados:", zh: "已安装：", es: "Instalado:", de: "Installiert:", fr: "Installé :", tr: "Yüklendi:", tw: "已安裝：", uk: "Установлено:") }, added.join(", ")));
    }
    if !removed.is_empty() {
        done.push(format!("{} {}", t!("Удалено:", "Removed:", ja: "削除:", pt: "Removidos:", zh: "已移除：", es: "Quitado:", de: "Entfernt:", fr: "Supprimé :", tr: "Kaldırıldı:", tw: "已移除：", uk: "Видалено:"), removed.join(", ")));
    }
    let done = done.join(". ");
    if !failed.is_empty() {
        return Err(format!("{}.{}", failed.join("; "), if done.is_empty() { String::new() } else { format!(" {done}.") }));
    }
    let note = if warned { t!(" Есть предупреждения (см. %LOCALAPPDATA%\\WinRust\\install.log).", " There are warnings (see %LOCALAPPDATA%\\WinRust\\install.log).", ja: " 警告があります (%LOCALAPPDATA%\\WinRust\\install.log を参照)。", pt: " Há avisos (veja %LOCALAPPDATA%\\WinRust\\install.log).", zh: " 有警告（见 %LOCALAPPDATA%\\WinRust\\install.log）。", es: " Hay advertencias (consulta %LOCALAPPDATA%\\WinRust\\install.log).", de: " Es gibt Warnungen (siehe %LOCALAPPDATA%\\WinRust\\install.log).", fr: " Il y a des avertissements (voir %LOCALAPPDATA%\\WinRust\\install.log).", tr: " Uyarılar var (bkz. %LOCALAPPDATA%\\WinRust\\install.log).", tw: " 發生警告（請參閱 %LOCALAPPDATA%\\WinRust\\install.log）。", uk: " Є попередження (див. %LOCALAPPDATA%\\WinRust\\install.log).") } else { "" };
    Ok(format!("{done}.{note}"))
}

/// A purge that has run stays on: unticking it would only delete purge.exe, the apps do not come back.
pub(crate) fn locked(i: usize) -> bool {
    PLUGINS[i].name == "purge" && INSTALLED[i].load(Relaxed)
}

pub(crate) unsafe fn ask(hwnd: HWND, d: Dialog) {
    DIALOG.set(Some(d));
    HOVER.set(None);
    InvalidateRect(hwnd, null(), 0);
}

pub(crate) unsafe fn close_dialog(hwnd: HWND, run: bool) {
    let Some(d) = DIALOG.take() else { return };
    HOVER.set(None);
    InvalidateRect(hwnd, null(), 0);
    if !run {
        return;
    }
    match d.act {
        Act::Rollback => start(hwnd, PLUGINS.len(), rollback),
        Act::InstallAll => {
            let h = hwnd as isize;
            start(hwnd, STARTING, move || apply(h))
        }
        Act::UpdatePicked => {
            let (h, picked, wipe) = (hwnd as isize, picked(), WIPE_SETTINGS.get());
            let steps: Vec<(usize, bool)> = picked.iter().map(|&i| (i, true)).collect();
            // the old installation goes first, whole; if it cannot, nothing new is installed
            start(hwnd, STARTING, move || clean_old(&picked, wipe).and_then(|()| apply_steps(h, steps, true)))
        }
    }
}
