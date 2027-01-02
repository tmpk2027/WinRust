//! rtaskmgr-win32: replaces Task Manager through an IFEO Debugger; ships rs-du (disk cleaner) next to it.
use crate::*;

pub(crate) const TM_KEY: &str = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe";

/// Another replacement's Debugger (Process Explorer's "Replace Task Manager" writes the same value), saved once, put back on uninstall.
pub(crate) const TM_STATE: &str = r"HKLM\SOFTWARE\plugin-launcher\rtaskmgr-win32";

/// Installed = our exe in the per-user or legacy folder, or a legacy IFEO takeover.
pub(crate) fn tm_installed() -> bool {
    any_component_file(r"rtaskmgr\rtaskmgr-win32.exe") || tm_ifeo_ours()
}

/// A legacy administrator IFEO Debugger pointing at our task manager.
pub(crate) fn tm_ifeo_ours() -> bool {
    reg_str(TM_KEY, "Debugger").is_some_and(|d| d.to_lowercase().contains("rtaskmgr"))
}

pub(crate) fn tm_dir() -> PathBuf {
    install_base().join("rtaskmgr")
}

// Image File Execution Options "Debugger": Windows starts our exe instead of taskmgr.exe (the system file stays untouched, so this is fully reversible).
pub(crate) fn tm_install() -> Result<(), String> {
    if elevated() {
      if let Some(old) = i18n::reg::get_text(TM_KEY, "Debugger").filter(|_| !tm_ifeo_ours() && reg_str(TM_STATE, "Debugger").is_none()) {
        run("reg", &["add", TM_STATE, "/v", "Debugger", "/t", "REG_SZ", "/d", &old, "/f"])?;
      }
    }
    with_payload(&["Task manager.exe", "rs-du.exe", "debloat.exe"], |d| {
        let dst = tm_dir().join("rtaskmgr-win32.exe");
        let _ = run("taskkill", &["/f", "/im", "rtaskmgr-win32.exe"]); // an update: a running exe cannot be overwritten
        fs::create_dir_all(tm_dir()).map_err(|e| e.to_string())?;
        put(&d.join("Task manager.exe"), &dst)?;
        put(&d.join("rs-du.exe"), &tm_dir().join("rs-du.exe"))?;
        put(&d.join("debloat.exe"), &tm_dir().join("debloat.exe"))?; // the Speed page's optional groups (updaters, Defender, NTFS, hosts)
        // the search (and the bar's Start panel) lists Start Menu shortcuts only, so without one the task manager is invisible to them
        soft(t!("ярлык в меню Пуск не создан, поиск не увидит диспетчер", "Start menu shortcut was not created, search will not find the task manager", ja: "スタート メニューのショートカットを作成できませんでした。検索でタスク マネージャーが見つかりません", pt: "O atalho do menu Iniciar não foi criado; a pesquisa não encontrará o gerenciador de tarefas", zh: "开始菜单快捷方式未创建，搜索将找不到任务管理器", es: "no se creó el acceso directo del menú Inicio; la búsqueda no encontrará el administrador de tareas", de: "Die Startmenü-Verknüpfung wurde nicht erstellt, die Suche findet den Task-Manager nicht", fr: "le raccourci du menu Démarrer n’a pas été créé ; le Gestionnaire des tâches ne sera pas trouvé par la recherche", tr: "Başlat menüsü kısayolu oluşturulamadı; arama Görev Yöneticisi'ni bulamayacak", tw: "未建立「開始」功能表捷徑，搜尋將找不到工作管理員", uk: "ярлик у меню «Пуск» не створено, пошук не побачить диспетчер завдань"), shortcut(&start_lnk("Task manager"), &dst, ""));
        // No scheduled task: a per-user exe must not run HighestAvailable, and a LeastPrivilege
        // task only handed every launch to another unelevated copy, which handed over again --
        // the task manager never opened. It opens unelevated now; "Restart as administrator"
        // in its menu goes through UAC. A stale task from an older install goes away.
        let _ = crate::task::delete("rtaskmgr");
        // IFEO takeover is system-wide and would point at a user-writable exe:
        // only an optional administrator run does it. Per-user installs leave
        // Ctrl+Shift+Esc opening the system Task Manager, said plainly.
        if elevated() {
            soft(t!("не удалось заменить диспетчер задач в реестре: Ctrl+Shift+Esc откроет системный; разрешите WinRust в антивирусе и обновите ещё раз",
                "could not replace Task Manager in the registry: Ctrl+Shift+Esc will open the system one; allow WinRust in your antivirus and update again",
                zh: "没能在注册表里替换任务管理器：Ctrl+Shift+Esc 会打开系统自带的；请在杀毒软件里放行 WinRust 后再更新一次",
                tw: "沒能在登錄檔裡取代工作管理員：Ctrl+Shift+Esc 會開啟系統內建的；請在防毒軟體裡放行 WinRust 後再更新一次"),
                run("reg", &["add", TM_KEY, "/v", "Debugger", "/t", "REG_SZ", "/d", &format!("\"{}\"", dst.display()), "/f"]));
        } else {
            let _ = optional_admin("Task Manager full-path takeover (Ctrl+Shift+Esc already opens WinRust Task Manager while the bar runs)");
        }
        Ok(())
    })
}

pub(crate) fn tm_uninstall() -> Result<(), String> {
    if tm_ifeo_ours() && !elevated() {
        // Deleting the exe would leave Ctrl+Shift+Esc pointing at nothing, and
        // reporting success would be a lie: nothing was removed.
        let _ = optional_admin("Task Manager takeover removal");
        return Err(t!("任务管理器的接管还在（需要管理员权限才能去掉），这次没有卸载；以管理员身份运行 WinRust 再卸载", "The Task Manager takeover is still in place (removing it needs administrator rights), so nothing was uninstalled; run WinRust as administrator and remove again", zh: "任务管理器的接管还在（需要管理员权限才能去掉），这次没有卸载；以管理员身份运行 WinRust 再卸载", tw: "工作管理員的接管還在（需要系統管理員權限才能去掉），這次沒有解除安裝；以系統管理員身分執行 WinRust 再解除安裝").into());
    }
    // first what the Speed page switched on (profile, shell blocks, debloat groups): it needs the exe and debloat.exe next to it.
    // On failure everything stays, so uninstalling again retries.
    let exe = tm_dir().join("rtaskmgr-win32.exe");
    if exe.is_file() {
        let _ = run("taskkill", &["/f", "/im", "rtaskmgr-win32.exe"]);
        out(&exe.display().to_string(), &["--undo-speed"])?;
    }
    let _ = fs::remove_file(tm_dir().join("debloat.exe"));
    let _ = fs::remove_file(start_lnk("Task manager"));
    let _ = fs::remove_file(legacy_start_lnk("Task manager"));
    let _ = crate::task::delete("rtaskmgr");
    // registry first: with the exe gone, taskmgr.exe would not start at all. Only our value: the key may hold
    // other IFEO settings (e.g. mitigation policies) that are not ours to remove. The replacement found at install comes back.
    match i18n::reg::get_text(TM_STATE, "Debugger") { // native read: reg.exe prints in the OEM code page
        Some(old) => run("reg", &["add", TM_KEY, "/v", "Debugger", "/t", "REG_SZ", "/d", &old, "/f"])?,
        None if tm_ifeo_ours() => run("reg", &["delete", TM_KEY, "/v", "Debugger", "/f"])?,
        None => {}
    }
    let _ = run("reg", &["delete", TM_STATE, "/f"]);
    let _ = run("taskkill", &["/f", "/im", "rtaskmgr-win32.exe"]);
    let _ = fs::remove_file(tm_dir().join("rtaskmgr-win32.exe"));
    cleaner_release(bar_dir().join("topbar.exe").is_file());
    // read the result back: a leftover exe or a takeover still pointing at it is
    // not a successful uninstall, however the individual steps reported
    let mut left: Vec<&str> = Vec::new();
    if tm_dir().join("rtaskmgr-win32.exe").is_file() { left.push("rtaskmgr-win32.exe"); }
    if tm_ifeo_ours() { left.push("IFEO"); }
    if crate::task::exists("rtaskmgr") { left.push("rtaskmgr task"); }
    if left.is_empty() {
        Ok(())
    } else {
        let left = left.join(", ");
        Err(tf!("任务管理器没有卸干净，还剩：{left}。重启电脑后再卸载一次", "Task Manager was not fully removed; still there: {left}. Restart the PC and remove again", zh: "任务管理器没有卸干净，还剩：{left}。重启电脑后再卸载一次", tw: "工作管理員沒有卸乾淨，還剩：{left}。重新啟動電腦後再解除安裝一次"))
    }
}

/// The drives with files in the disk cleaner's quarantine: it keeps a non-empty list for each drive next to its exe.
fn quarantined() -> Vec<char> {
    ('A'..='Z').filter(|d| fs::metadata(tm_dir().join(format!("quarantine-{d}.tsv"))).is_ok_and(|m| m.len() > 0)).collect()
}

/// The cleaner promises that quarantined files go after 30 days, also when it is not opened again.
/// Spawns once detached so a slow or busy drive never blocks the hourly update check.
pub(crate) fn purge_old_quarantine() {
    let exe = tm_dir().join("rs-du.exe");
    if quarantined().is_empty() || !exe.is_file() {
        return;
    }
    if let Err(e) = Command::new(&exe).arg("--purge-old").creation_flags(0x0800_0000).spawn() {
        log(&format!("quarantine purge spawn: {e}"));
    }
}

/// rs-du (disk cleaner) lives in the task manager folder and is shared by rtaskmgr-win32 and the topbar menu:
/// it goes away only when the other plugin is gone too, and stays while files are in its quarantine: nothing else can bring
/// them back or free their space.
pub(crate) fn cleaner_release(other_installed: bool) {
    let exe = tm_dir().join("rs-du.exe");
    let held = quarantined();
    if !other_installed && held.is_empty() {
        let _ = fs::remove_file(&exe);
    } else if !other_installed {
        let exe = exe.display();
        for d in held {
            WARN.lock().unwrap().push(tf!("в карантине чистильщика остались файлы: \"{exe}\" {d}: --restore вернёт их, --purge удалит", "files are left in the disk cleaner's quarantine: \"{exe}\" {d}: --restore brings them back, --purge deletes them", ja: "ディスク クリーナーの隔離にファイルが残っています: \"{exe}\" {d}: --restore で復元、--purge で削除", pt: "há arquivos na quarentena do limpador de disco: \"{exe}\" {d}: --restore os traz de volta, --purge os exclui", zh: "磁盘清理工具的隔离区中仍有文件：\"{exe}\" {d}: --restore 可恢复，--purge 可删除", es: "quedan archivos en la cuarentena del limpiador de disco: \"{exe}\" {d}: --restore los recupera, --purge los elimina", de: "in der Quarantäne der Datenträgerbereinigung liegen noch Dateien: \"{exe}\" {d}: --restore holt sie zurück, --purge löscht sie", fr: "des fichiers restent dans la quarantaine du nettoyeur de disque : \"{exe}\" {d}: --restore les récupère, --purge les supprime", tr: "disk temizleyicinin karantinasında dosyalar kaldı: \"{exe}\" {d}: --restore geri getirir, --purge siler", tw: "磁碟清理工具的隔離區中仍有檔案：\"{exe}\" {d}: --restore 可還原，--purge 可刪除", ko: "디스크 정리 도구의 격리 폴더에 파일이 남아 있습니다: \"{exe}\" {d}: --restore는 복원, --purge는 삭제", uk: "у карантині очищувача лишилися файли: \"{exe}\" {d}: --restore поверне їх, --purge видалить"));
        }
    }
    let _ = fs::remove_dir(tm_dir()); // only succeeds when empty
}
