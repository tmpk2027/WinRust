use super::*;

pub(crate) fn probe_latest() -> Result<Option<String>, String> {
    let r = probe();
    match &r {
        Ok(Some(v)) => save_state(Some(v), &format!("Update available: {v}")),
        Ok(None) => save_state(None, "Up to date"),
        Err(e) => save_state(None, e),
    }
    r
}

/// The installed WinRust version being tracked (so a standalone `WinRust Updater.exe` still detects updates
/// for an older `v0.8.6` `WinRust.exe` and stays intact even after updating to `v0.8.7`).
pub(crate) fn tracked_version() -> String {
    i18n::install::installed_version().unwrap_or_else(|| current().to_string())
}

pub(super) fn is_standalone_updater() -> bool {
    let me = env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    let upd = i18n::install::updater_exe().canonicalize().ok();
    me.is_some() && me == upd
}

pub(super) fn probe() -> Result<Option<String>, String> {
    if !i18n::install::RELEASES_FIT_CPU {
        return Err(i18n::install::no_release_for_cpu());
    }
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let work = env::temp_dir().join(format!("winrust-vercheck-{}-{nonce}", std::process::id()));
    fs::create_dir(&work).map_err(|e| e.to_string())?;
    let base_ver = tracked_version();
    let r = available_version(BASE, &work, KEY, &base_ver, &CurlTransport);
    let _ = fs::remove_dir_all(&work);
    r
}

pub(crate) fn manual_check(confirm: impl FnOnce(&str) -> bool) -> Result<String, String> {
    let result = probe();
    let available = matches!(result, Ok(Some(_)));
    let applied = engine::manual_update(result, confirm, |v| autoupdate(Some(v)))?;
    Ok(applied.unwrap_or_else(|| if available {
        t!("Обновление отменено", "Update canceled", tw: "已取消更新", uk: "Оновлення скасовано", es: "Actualización cancelada").into()
    } else { String::new() }))
}

pub(super) fn check(work: &Path, approved: Option<&str>) -> Result<String, String> {
    if !i18n::install::RELEASES_FIT_CPU {
        return Ok(i18n::install::no_release_for_cpu()); // not an error: the scheduled run still applies this build's own payload
    }
    let running = env::current_exe().ok().and_then(|p| p.canonicalize().ok()).zip(self_exe().canonicalize().ok());
    let running_own = if running.is_some_and(|(running, own)| running == own) {
        ver(current())
    } else if is_standalone_updater() {
        ver(&tracked_version())
    } else {
        None
    };
    let cfg = ReleaseConfig { base: BASE, approved, work, home: &home(), running_own: running_own.as_deref(), key: KEY };
    check_release(&cfg, &CurlTransport, &targets, &put)
}

/// After install / uninstall: the task and the installer copy exist exactly while at least one plugin is installed. An
/// antivirus can take the search's exe; its uninstall still needs the journal in home() to give Windows Search back.
pub(crate) fn updater_sync() {
    if PLUGINS.iter().any(|p| (p.installed)()) || leftovers("rust-search") {
        soft(t!("не удалось удалить почасовую задачу автообновления", "the hourly automatic-update task could not be removed", zh: "每小时自动更新任务未能删除", tw: "每小時自動更新排程工作未能刪除", uk: "не вдалося видалити погодинне завдання автооновлення", es: "no se pudo eliminar la tarea horaria de actualización automática"), enable());
    } else {
        let _ = crate::task::stop(TASK); // fails when the watcher is not running; what matters is that home() goes below
        let _ = crate::task::delete(TASK);
        let _ = fs::remove_file(start_lnk(UPDATER_LNK));
        let _ = fs::remove_file(legacy_start_lnk(UPDATER_LNK));
        let _ = fs::remove_file(i18n::install::updater_exe());
        notify_ui::unregister_toast();
        let _ = run("reg", &["delete", ARP, "/f"]);
        if elevated() {
            let _ = run("reg", &["delete", LEGACY_ARP_KEY, "/f"]);
            let legacy_home = i18n::install::legacy_home();
            if legacy_home.is_dir() { soft("WinRust (legacy)", swap::remove_dir(&legacy_home, 10)); }
        } else if i18n::reg::exists(LEGACY_ARP_KEY, None) || i18n::install::legacy_home().is_dir() {
            let _ = optional_admin("old administrator WinRust entry/folder");
        }
        // Removed from "Installed apps" this very copy runs from there: a running exe cannot delete
        // itself, so home() used to stay behind and the removal looked unfinished. Leave a marker
        // and a detached cmd that deletes the folder a few seconds after this process exits; a
        // reinstall in between removes the marker (enable) and cancels the deletion.
        let own = env::current_exe().and_then(|p| p.canonicalize()).ok().zip(home().canonicalize().ok()).is_some_and(|(me, h)| me.starts_with(h));
        if own {
            let marker = home().join(".uninstall-pending");
            let _ = fs::write(&marker, b"");
            let cmd = format!("timeout /t 3 /nobreak >nul & if exist \"{}\" rmdir /s /q \"{}\"", marker.display(), home().display());
            let spawned = Command::new(i18n::launch::system_program("cmd.exe")).args(["/c", &cmd]).creation_flags(0x0800_0000).spawn();
            if spawned.is_err() {
                soft("WinRust", swap::remove_dir(&home(), 1));
            }
        } else {
            soft("WinRust", swap::remove_dir(&home(), 50));
        }
    }
}

/// Switches between silent auto-install (default) and notify-only (popup with Not now / Update now).
pub(crate) fn set_notify_only(on: bool) -> Result<String, String> {
    run("reg", &["add", ARP, "/v", "AutoUpdateNotifyOnly", "/t", "REG_DWORD", "/d", if on { "1" } else { "0" }, "/f"])?;
    let msg = if on {
        t!("уведомления перед установкой включены", "notify before installing enabled", ja: "インストール前の通知を有効にしました", pt: "notificação antes de instalar ativada", zh: "已启用安装前通知", es: "aviso antes de instalar activado", de: "Benachrichtigung vor der Installation aktiviert", fr: "notification avant installation activée", tr: "yüklemeden önce bildirim etkin", tw: "已啟用安裝前通知", ko: "설치 전 알림 사용", uk: "сповіщення перед встановленням увімкнено").to_string()
    } else {
        t!("тихая автоустановка включена", "silent auto-install enabled", ja: "サイレント自動インストールを有効にしました", pt: "instalação automática silenciosa ativada", zh: "已启用静默自动安装", es: "instalación automática silenciosa activada", de: "stille automatische Installation aktiviert", fr: "installation automatique silencieuse activée", tr: "sessiz otomatik yükleme etkin", tw: "已啟用靜默自動安裝", ko: "자동 무음 설치 사용", uk: "тихе автовстановлення увімкнено").to_string()
    };
    log(&format!("autoupdate: {msg}"));
    Ok(msg)
}

/// The hourly automatic-update task is disabled for good: whatever the caller asks,
/// persist `AutoUpdate=0`, stop and delete any existing `WinRust-update` task, and
/// say so plainly. Manual checks / user-approved updates still work.
pub(crate) fn set_autoupdate(_on: bool) -> Result<String, String> {
    run("reg", &["add", ARP, "/v", "AutoUpdate", "/t", "REG_DWORD", "/d", "0", "/f"])?;
    remove_hourly_task().map_err(|e| {
        log(&format!("autoupdate: remove hourly task: {e}"));
        tf!("每小时自动更新任务已禁用，但旧任务未能删除: {e}", "Hourly automatic updates are disabled, but the old task could not be removed: {e}", tw: "每小時自動更新排程工作已停用，但舊工作未能刪除：{e}", uk: "Погодинне автооновлення вимкнено, але старе завдання не видалено: {e}", es: "La actualización automática horaria está desactivada, pero no se pudo eliminar la tarea anterior: {e}")
    })?;
    let msg = t!("每小时自动更新任务已禁用，请手动检查更新", "hourly automatic-update task disabled; check for updates manually", ja: "1時間ごとの自動更新タスクは無効です。手動で確認してください", pt: "tarefa horária de atualização automática desativada; verifique manualmente", zh: "每小时自动更新任务已禁用，请手动检查更新", es: "tarea horaria de actualización automática desactivada; comprueba manualmente", de: "stündliche Auto-Update-Aufgabe deaktiviert; bitte manuell prüfen", fr: "tâche horaire de mise à jour automatique désactivée ; vérifiez manuellement", tr: "saatlik otomatik güncelleme görevi devre dışı; elle denetleyin", tw: "每小時自動更新排程工作已停用，請手動檢查更新", ko: "매시간 자동 업데이트 작업이 비활성화되었습니다. 수동으로 확인하세요", uk: "погодинне завдання автооновлення вимкнено; перевіряйте вручну").to_string();
    log(&format!("autoupdate: {msg}"));
    Ok(msg)
}

/// Stops and deletes the legacy hourly `WinRust-update` task if present.
/// A missing task is success; a present one that cannot be deleted is an error.
pub(super) fn remove_hourly_task() -> Result<(), String> {
    // exists() answers false while Task Scheduler is resting after a timeout,
    // so deletion is attempted and only a task still there afterwards fails
    let _ = crate::task::stop(TASK); // a running copy must not survive deletion
    match crate::task::delete(TASK) {
        Ok(()) => Ok(()),
        Err(e) if crate::task::exists(TASK) => Err(e),
        Err(_) => Ok(()), // already gone
    }
}

/// Keeps `WinRust Updater.exe` and its Start Menu shortcut mutually exclusive with `rust-settings`:
/// - When `rust-settings` IS installed: removes `WinRust Updater.exe` (or moves it aside to `.old` if running)
///   and deletes the `WinRust Updater` Start Menu shortcut so Settings handles all updates.
/// - When `rust-settings` is NOT installed (and at least one plugin is installed): creates or swap-updates
///   `WinRust Updater.exe` from `source_exe` when missing or different, and ensures the `WinRust Updater`
///   Start Menu shortcut exists.
pub(crate) fn sync_updater_presence(source_exe: &Path) {
    let upd_exe = i18n::install::updater_exe();
    let lnk = start_lnk(UPDATER_LNK);
    if i18n::install::settings_installed() {
        let _ = fs::remove_file(&lnk);
        if upd_exe.is_file() && fs::remove_file(&upd_exe).is_err() {
            let old = PathBuf::from(format!("{}.old", upd_exe.display()));
            let _ = fs::remove_file(&old);
            let _ = fs::rename(&upd_exe, &old);
        }
        notify_ui::refresh_toast_if_registered();
        return;
    }
    if !PLUGINS.iter().any(|p| (p.installed)()) {
        return;
    }
    let plan = swap::plan_updater_sync(source_exe, &upd_exe, &lnk);
    match plan.binary {
        swap::BinarySync::Keep => {}
        swap::BinarySync::Copy => soft("WinRust Updater.exe", put(source_exe, &upd_exe)),
        swap::BinarySync::Swap => soft("WinRust Updater.exe", swap::swap_all(source_exe, std::slice::from_ref(&upd_exe))),
    }
    if plan.write_shortcut {
        let target = if upd_exe.is_file() { upd_exe } else { self_exe() };
        soft(UPDATER_LNK, shortcut(&lnk, &target, "--updater"));
    }
    notify_ui::refresh_toast_if_registered();
}

/// The one user-visible version: this build, or the newer already-installed
/// one when an old downloaded installer runs over it. Every surface writes
/// this same value (version.txt + ARP DisplayVersion; the installer window
/// and file properties already carry it from build.rs), so the number can
/// advance but never roll back (129 must not become 119 again).
pub(super) fn unified_version() -> String {
    match i18n::install::installed_version() {
        Some(v) if marker_outdated(current(), &v) => v,
        _ => current().to_string(),
    }
}

pub(super) fn enable() -> Result<(), String> {
    let me = env::current_exe().map_err(|e| e.to_string())?;
    fs::create_dir_all(home()).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(home().join(".uninstall-pending")); // a reinstall cancels the pending self-delete
    let same = me.canonicalize().ok().zip(self_exe().canonicalize().ok()).is_some_and(|(a, b)| a == b);
    // a long-ago downloaded installer must not replace a newer updater: version.txt would go on calling it current.
    // Judge "newer" by the unified version (any marker), not version.txt alone.
    let unified = unified_version();
    let newer = (self_exe().is_file() && marker_outdated(current(), &unified)).then(|| unified.clone());
    if !same && newer.is_none() {
        soft("WinRust.exe", place_own(&me, &self_exe(), &put)); // version/ARP below still land
    }
    // version.txt is the single source of truth and always names the unified
    // version, or About/taskbar keep showing the old number (#836, 129 -> 119).
    soft("version.txt", winrust_common::style::write_atomic_bytes(&version_file(), unified.as_bytes()).map_err(|e| e.to_string()));
    let exe = self_exe().display().to_string();
    let uninstall = format!("\"{exe}\" rollback --yes");
    let display = unified.trim_start_matches('v').to_string();
    let vals = [("DisplayName", "REG_SZ", "WinRust"), ("DisplayVersion", "REG_SZ", &display), ("Publisher", "REG_SZ", "Lemxy"), ("DisplayIcon", "REG_SZ", &exe), ("UninstallString", "REG_SZ", &uninstall), ("NoModify", "REG_DWORD", "1"), ("NoRepair", "REG_DWORD", "1"), ("AutoUpdate", "REG_DWORD", "0")];
    for (name, kind, data) in vals {
        soft(t!("нет записи в «Установленных приложениях»", "no entry in Installed apps", ja: "インストール済みアプリに登録されませんでした", pt: "sem entrada em Aplicativos instalados", zh: "未添加到“已安装的应用”", es: "no hay entrada en Aplicaciones instaladas", de: "kein Eintrag unter „Installierte Apps“", fr: "aucune entrée dans les applications installées", tr: "Yüklü uygulamalar listesinde kayıt yok", tw: "「已安裝的應用程式」中沒有項目", uk: "немає запису в «Установлених програмах»"), run("reg", &["add", ARP, "/v", name, "/t", kind, "/d", data, "/f"]));
    }
    if elevated() {
        let _ = run("reg", &["delete", LEGACY_ARP_KEY, "/f"]);
    }
    let installed_self = self_exe();
    sync_updater_presence(swap::updater_source(newer.is_some(), &installed_self, &me));
    // The hourly task used to purge rs-du's 30-day quarantine; do it on
    // install/update instead (detached, never blocks), then make sure the
    // hourly automatic-update task itself is gone and never recreated.
    crate::install::purge_old_quarantine();
    remove_hourly_task()
}

/// After a manual install/uninstall: write the one unified version to
/// version.txt and ARP DisplayVersion together, always. `plugins.txt` is not
/// a displayed version at all -- it is the internal "embedded payload fully
/// applied" stamp, so it advances only once every installed payload file
/// really is this build's copy; a partial update leaves it behind and the
/// updater still finishes the apply from the embedded payload. Because
/// `installed_version()` takes the newest marker, a lagging plugins.txt can
/// no longer drag About/taskbar/Settings back (129 shown as 119).
pub(crate) fn sync_version_markers() {
    if !PLUGINS.iter().any(|p| (p.installed)()) {
        return; // nothing installed: updater_sync removes home(), markers must not resurrect it
    }
    let unified = unified_version();
    let _ = fs::create_dir_all(home());
    soft("version.txt", winrust_common::style::write_atomic_bytes(&version_file(), unified.as_bytes()).map_err(|e| e.to_string()));
    sync_arp_version(&unified);
    if marker_outdated(current(), &unified) {
        return; // older installer over a newer release: never touch its payload stamp
    }
    let pending = PAYLOAD.iter().any(|(name, bytes)| {
        let sha = sha256_hex(bytes);
        targets(name).iter().any(|t| !matches!(needs_update(name, t, &sha), Ok(false)))
    });
    if !pending {
        soft("plugins.txt", winrust_common::style::write_atomic_bytes(&home().join("plugins.txt"), current().as_bytes()).map_err(|e| e.to_string()));
    }
}
