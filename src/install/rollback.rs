//! Full removal (`rollback`) and the pre-install environment check. Components live in their own
//! Program Files folders (topbar, rs-search, rtaskmgr, ...), not in Program Files\WinRust: that one
//! holds only the installer copy and the journal. A removal that deletes just WinRust\ leaves every
//! component, its task and its registry takeover behind, so rollback stops the update task first,
//! uninstalls every plugin that is installed or merely left over, then sweeps the known folders and
//! says plainly which path could not be deleted instead of reporting success.
use crate::*;

/// Something of the plugin is still there although its main exe is gone (an antivirus took it, a
/// half-finished install): it must stay removable, or its task/IFEO/shell takeover is orphaned.
pub(crate) fn leftovers(name: &str) -> bool {
    let dir = match name {
        // its uninstall replays the journal; the folder counts too (rs.exe may be gone, tasks stay)
        "rust-search" => return winrust_common::install::home().join(r"journal\rust-search.txt").is_file()
            || legacy_base().join(r"WinRust\journal\rust-search.txt").is_file() || prog_dir().is_dir()
            || legacy_base().join("rs-search").is_dir(),
        "rtaskmgr-win32" => return tm_dir().is_dir() || tm_installed(),
        "topbar" => bar_dir(),
        "rust-explorer" => rx_dir(),
        "wiztree" => wz_dir(),
        "photoview" => pv_dir(),
        "rust-settings" => st_dir(),
        "rust-shortcuts" => ks_dir(),
        "rust-explorer-app" => files_dir(),
        "wintools" => wt_dir(), // Notepad and the rest are still redirected to the exe that is gone
        "debloat" => db_dir(),
        "purge" => pu_dir(),
        "rust-store" => store_dir(),
        _ => return false,
    };
    dir.is_dir() || legacy_component_dir(name).is_some_and(|d| d.is_dir())
}

/// The legacy administrator folder of a component, by plugin name.
pub(crate) fn legacy_component_dir(name: &str) -> Option<PathBuf> {
    let dir = match name {
        "rust-search" => "rs-search", "rtaskmgr-win32" => "rtaskmgr", "topbar" => "topbar",
        "rust-explorer" => "rust-explorer", "wiztree" => "winrust-disk", "photoview" => "photoview",
        "rust-settings" => "rust-settings", "rust-shortcuts" => "rust-shortcuts",
        "rust-explorer-app" => "winrust-files", "wintools" => "wintools", "debloat" => "debloat",
        "purge" => "purge", "rust-store" => "rust-store", _ => return None,
    };
    Some(legacy_base().join(dir))
}

/// Every folder a component installs into. Never Program Files\wiztree: that may be the real
/// WizTree's folder (#410); our old exe there is taken out by wiztree's own uninstall.
fn component_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![prog_dir(), tm_dir(), bar_dir(), rx_dir(), wz_dir(), pv_dir(), st_dir(), ks_dir(), files_dir(), wt_dir(), db_dir(), pu_dir(), store_dir()];
    for name in ["rust-search", "rtaskmgr-win32", "topbar", "rust-explorer", "wiztree", "photoview", "rust-settings", "rust-shortcuts", "rust-explorer-app", "wintools", "debloat", "purge", "rust-store"] {
        if let Some(d) = legacy_component_dir(name) { dirs.push(d); }
    }
    dirs
}

/// The folder a component installs into, by plugin name (the clean update sweeps only the picked ones).
pub(crate) fn component_dir(name: &str) -> Option<PathBuf> {
    Some(match name {
        "rust-search" => prog_dir(),
        "rtaskmgr-win32" => tm_dir(),
        "topbar" => bar_dir(),
        "rust-explorer" => rx_dir(),
        "wiztree" => wz_dir(),
        "photoview" => pv_dir(),
        "rust-settings" => st_dir(),
        "rust-shortcuts" => ks_dir(),
        "rust-explorer-app" => files_dir(),
        "wintools" => wt_dir(),
        "debloat" => db_dir(),
        "purge" => pu_dir(),
        "rust-store" => store_dir(),
        _ => return None,
    })
}

/// Deletes the known component folders that an uninstall left behind (a running exe, rs-du.exe next
/// to the task manager, a file an antivirus held). Running copies are ended by path first and a
/// still-locked exe is renamed aside (Windows allows renaming a running exe) and deleted again.
/// Returns the paths that are still there. The disk cleaner's quarantine is kept: it holds the
/// user's deleted files for recovery, and its warning already said so.
pub(crate) fn sweep_dirs(dirs: &[PathBuf]) -> Vec<String> {
    let mut left = vec![];
    for dir in dirs {
        let dir = dir.clone();
        if !dir.is_dir() {
            continue;
        }
        if dir == tm_dir() && ('A'..='Z').any(|d| fs::metadata(dir.join(format!("quarantine-{d}.tsv"))).is_ok_and(|m| m.len() > 0)) {
            continue;
        }
        for _ in 0..12 {
            if fs::remove_dir_all(&dir).is_ok() || !dir.exists() {
                break;
            }
            // end whatever still runs out of this folder, then try again
            if let Ok(entries) = fs::read_dir(&dir) {
                for e in entries.flatten() {
                    if e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
                        i18n::proc::kill_exe(&e.path());
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        if dir.is_dir() {
            if let Ok(entries) = fs::read_dir(&dir) {
                for e in entries.flatten() {
                    let p = e.path();
                    if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
                        let aside = PathBuf::from(format!("{}.del-{}", p.display(), std::process::id()));
                        let _ = fs::rename(&p, &aside);
                        let _ = fs::remove_file(&aside);
                    }
                }
            }
            let _ = fs::remove_dir_all(&dir);
        }
        if dir.is_dir() && elevated() {
            // a folder whose ACL refuses an elevated admin: take ownership and grant
            // Administrators full control, then delete again instead of leaving it behind
            let d = dir.display().to_string();
            let _ = run("takeown", &["/f", &d, "/r", "/d", "y"]);
            let _ = run("icacls", &[&d, "/grant", "*S-1-5-32-544:F", "/t", "/c", "/q"]);
            for _ in 0..6 {
                if fs::remove_dir_all(&dir).is_ok() || !dir.exists() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
        if dir.is_dir() {
            left.push(dir.display().to_string());
        }
    }
    left
}

pub(crate) fn rollback() -> Result<String, String> {
    WARN.lock().unwrap().clear();
    init_soft();
    // the SYSTEM watcher runs from Program Files\WinRust\WinRust.exe and would lock it (and could
    // reinstall a component mid-removal): stop and delete its task before anything else
    let _ = crate::task::stop("WinRust-update");
    let _ = crate::task::delete("WinRust-update");
    i18n::proc::kill_exe(&i18n::install::updater_exe());
    // reverse install order: rust-explorer (which switched Explorer off) goes before topbar, else the session is left with no panel and no shell
    let mut errs: Vec<String> = Vec::new();
    for p in PLUGINS.iter().rev().filter(|p| (p.installed)() || leftovers(p.name)) {
        if crate::ui::CANCEL.load(Relaxed) {
            errs.push(t!("отменено пользователем: остальные компоненты не тронуты", "cancelled by the user: the remaining components were left alone", zh: "用户已取消：后面的组件没有动", tw: "使用者已取消：後面的元件沒有動").into());
            break;
        }
        if let Some(e) = p.actions.and_then(|a| a.1().err()) {
            errs.push(format!("{}: {e}", p.name));
        }
    }
    updater_sync(); // nothing left: the update task, the ARP entry and the installer copy go too
    errs.extend(sweep_orphans(&PLUGINS.iter().map(|p| p.name).collect::<Vec<_>>()));
    let left_all = sweep_dirs(&component_dirs());
    let (left, legacy_left): (Vec<String>, Vec<String>) = left_all.into_iter()
        .partition(|p| elevated() || !Path::new(p).starts_with(legacy_base()));
    for p in &legacy_left {
        let _ = optional_admin(p);
    }
    if !left.is_empty() {
        let paths = left.join(", ");
        errs.push(tf!("не удалось удалить папки: {paths}. Перезагрузите компьютер и запустите удаление ещё раз; если папка останется, удалите её вручную от имени администратора",
            "could not delete these folders: {paths}. Restart the PC and run the removal again; if a folder stays, delete it manually as administrator",
            ja: "次のフォルダーを削除できませんでした: {paths}。PC を再起動してもう一度削除を実行してください。残る場合は管理者として手動で削除してください",
            pt: "não foi possível excluir estas pastas: {paths}. Reinicie o PC e execute a remoção de novo; se uma pasta ficar, exclua-a manualmente como administrador",
            zh: "没能删掉这些文件夹：{paths}。请重启电脑后再运行一次卸载；如果还在，就以管理员身份手动删掉它",
            es: "no se pudieron eliminar estas carpetas: {paths}. Reinicia el PC y ejecuta la desinstalación de nuevo; si una carpeta queda, elimínala manualmente como administrador",
            de: "diese Ordner konnten nicht gelöscht werden: {paths}. PC neu starten und die Entfernung erneut ausführen; bleibt ein Ordner, als Administrator manuell löschen",
            fr: "impossible de supprimer ces dossiers : {paths}. Redémarrez le PC et relancez la désinstallation ; si un dossier reste, supprimez-le manuellement en administrateur",
            tr: "bu klasörler silinemedi: {paths}. Bilgisayarı yeniden başlatıp kaldırmayı tekrar çalıştırın; klasör kalırsa yönetici olarak elle silin",
            tw: "沒能刪掉這些資料夾：{paths}。請重新啟動電腦後再執行一次解除安裝；如果還在，就以系統管理員身分手動刪掉它",
            uk: "не вдалося видалити ці папки: {paths}. Перезавантажте комп'ютер і запустіть видалення ще раз; якщо папка лишиться, видаліть її вручну від імені адміністратора"));
    }
    let warnings = WARN.lock().unwrap().join(" | ");
    let note = if warnings.is_empty() { String::new() } else {
        log(&format!("rollback: {warnings}"));
        t!(" Есть предупреждения (см. %LOCALAPPDATA%\\WinRust\\install.log).", " See warnings in %LOCALAPPDATA%\\WinRust\\install.log.", ja: " 警告は %LOCALAPPDATA%\\WinRust\\install.log を参照してください。", pt: " Veja os avisos em %LOCALAPPDATA%\\WinRust\\install.log.", zh: " 警告请见 %LOCALAPPDATA%\\WinRust\\install.log。", es: " Consulta las advertencias en %LOCALAPPDATA%\\WinRust\\install.log.", de: " Warnungen siehe %LOCALAPPDATA%\\WinRust\\install.log.", fr: " Voir les avertissements dans %LOCALAPPDATA%\\WinRust\\install.log.", tr: " %LOCALAPPDATA%\\WinRust\\install.log dosyasındaki uyarıları inceleyin.", tw: " 請參閱 %LOCALAPPDATA%\\WinRust\\install.log 中的警告。", uk: " Див. попередження у %LOCALAPPDATA%\\WinRust\\install.log.").to_string()
    };
    if errs.is_empty() {
        Ok(tf!("Все плагины удалены.{note}", "All plugins removed.{note}", ja: "すべてのプラグインを削除しました。{note}", pt: "Todos os plugins foram removidos.{note}", zh: "所有插件已移除。{note}", es: "Se quitaron todos los plugins.{note}", de: "Alle Plugins entfernt.{note}", fr: "Tous les composants ont été supprimés.{note}", tr: "Bütün pluginler yok edildi 💥.{note}", tw: "所有外掛程式已移除。{note}", uk: "Усі плагіни видалено.{note}"))
    } else {
        Err(format!("{}{note}", errs.join("; ")))
    }
}

/// Before installing: the differences that make the same package install on one PC and fail on
/// another, checked up front and logged, so a failure names its cause instead of a bare os error.
/// Nothing here stops the install: an old Windows build or a tight disk is a
/// plain warning and the install still tries (early versions installed on
/// such PCs; refusing outright was another "later versions will not install").
pub(crate) fn preflight() -> Result<(), String> {
    let build = i18n::windows_build();
    log(&format!("preflight: windows build {build}, arch {}, elevated {}", std::env::consts::ARCH, i18n::proc::elevated()));
    if build != 0 && build < 19045 {
        WARN.lock().unwrap().push(tf!("Windows слишком старая (сборка {build}): WinRust нужен Windows 10 22H2 (19045) или Windows 11. Обновите Windows и попробуйте снова",
            "Windows is too old (build {build}): WinRust needs Windows 10 22H2 (19045) or Windows 11. Update Windows and try again",
            ja: "Windows が古すぎます (ビルド {build}): WinRust には Windows 10 22H2 (19045) 以降か Windows 11 が必要です。Windows を更新してください",
            pt: "O Windows é antigo demais (build {build}): o WinRust precisa do Windows 10 22H2 (19045) ou Windows 11. Atualize o Windows e tente de novo",
            zh: "Windows 版本太旧（内部版本 {build}）：WinRust 需要 Windows 10 22H2（19045）或 Windows 11。请先更新 Windows 再装",
            es: "Windows es demasiado antiguo (compilación {build}): WinRust necesita Windows 10 22H2 (19045) o Windows 11. Actualiza Windows e inténtalo de nuevo",
            de: "Windows ist zu alt (Build {build}): WinRust braucht Windows 10 22H2 (19045) oder Windows 11. Windows aktualisieren und erneut versuchen",
            fr: "Windows est trop ancien (build {build}) : WinRust exige Windows 10 22H2 (19045) ou Windows 11. Mettez Windows à jour et réessayez",
            tr: "Windows çok eski (yapı {build}): WinRust için Windows 10 22H2 (19045) veya Windows 11 gerekir. Windows'u güncelleyip tekrar deneyin",
            tw: "Windows 版本太舊（組建 {build}）：WinRust 需要 Windows 10 22H2（19045）或 Windows 11。請先更新 Windows 再安裝",
            uk: "Windows застара (збірка {build}): WinRust потребує Windows 10 22H2 (19045) або Windows 11. Оновіть Windows і спробуйте ще раз"));
    }
    if !i18n::install::RELEASES_FIT_CPU {
        WARN.lock().unwrap().push(i18n::install::no_release_for_cpu());
    }
    // unpacking + staging + the installed copies need roughly the payload
    // twice over; say so up front instead of dying mid-copy on a full disk
    let need: u64 = PAYLOAD.iter().map(|(_, b)| b.len() as u64).sum::<u64>() * 2 + 64 * 1024 * 1024;
    if let Some(free) = free_space(&install_base()) {
        log(&format!("preflight: free {free}, payload needs about {need}"));
        if free < need {
            WARN.lock().unwrap().push(tf!("на диске мало места (свободно {} МБ, нужно около {} МБ): освободите место, если установка не пройдёт", "little disk space left ({} MB free, about {} MB needed): free some space if the install fails", zh: "磁盘空间不足（剩余 {} MB，约需 {} MB）：如果装不上，请先清理空间", tw: "磁碟空間不足（剩餘 {} MB，約需 {} MB）：如果裝不上，請先清理空間", free / 1048576, need / 1048576));
        }
    }
    Ok(())
}

fn free_space(dir: &Path) -> Option<u64> {
    #[link(name = "kernel32")]
    unsafe extern "system" { fn GetDiskFreeSpaceExW(dir: *const u16, free: *mut u64, total: *mut u64, all: *mut u64) -> i32; }
    let mut probe = dir.to_path_buf();
    while !probe.exists() { probe.pop(); }
    let w = i18n::utf16::wide(&probe.display().to_string());
    let mut free = 0u64;
    (unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut free, null_mut(), null_mut()) } != 0).then_some(free)
}

/// A raw install failure in plain words: what probably caused it on this PC and what to do.
/// The original error stays at the end for the log.
pub(crate) fn explain(e: &str) -> String {
    let low = e.to_ascii_lowercase();
    let hint: Option<&str> = if low.contains("os error 5") || low.contains("access is denied") || low.contains("access denied") {
        Some(t!("нет доступа: чаще всего это антивирус, блокирующий неподписанный установщик, или старая копия компонента, которая ещё работает. Разрешите WinRust в антивирусе (или временно отключите его), закройте старые компоненты и попробуйте снова",
            "access denied: most often an antivirus blocking the unsigned installer, or an old copy of the component still running. Allow WinRust in the antivirus (or pause it), close the old components and try again",
            ja: "アクセスが拒否されました: 多くは未署名インストーラーを止めるウイルス対策ソフトか、まだ動いている旧コンポーネントです。ウイルス対策で WinRust を許可し、旧コンポーネントを閉じて再試行してください",
            pt: "acesso negado: geralmente um antivírus bloqueando o instalador não assinado, ou uma cópia antiga do componente ainda em execução. Permita o WinRust no antivírus, feche os componentes antigos e tente de novo",
            zh: "没权限/被拒绝：最常见是杀毒软件拦了这个没签名的安装包，或者旧组件还在运行。请在杀毒软件里放行 WinRust（或暂时关掉它），关掉旧组件后再装",
            es: "acceso denegado: casi siempre un antivirus bloqueando el instalador sin firmar, o una copia antigua del componente aún en ejecución. Permite WinRust en el antivirus, cierra los componentes antiguos e inténtalo de nuevo",
            de: "Zugriff verweigert: meist ein Antivirenprogramm, das den unsignierten Installer blockiert, oder eine noch laufende alte Komponente. WinRust im Antivirenprogramm erlauben, alte Komponenten schließen und erneut versuchen",
            fr: "accès refusé : le plus souvent un antivirus qui bloque l’installeur non signé, ou une ancienne copie du composant encore en cours. Autorisez WinRust dans l’antivirus, fermez les anciens composants et réessayez",
            tr: "erişim reddedildi: çoğu zaman imzasız kurucuyu engelleyen antivirüs ya da hâlâ çalışan eski bileşen. Antivirüste WinRust'a izin verin, eski bileşenleri kapatıp tekrar deneyin",
            tw: "沒權限/被拒絕：最常見是防毒軟體攔了這個沒簽章的安裝包，或者舊元件還在執行。請在防毒軟體裡放行 WinRust（或暫時關掉它），關掉舊元件後再安裝",
            uk: "доступ заборонено: найчастіше антивірус блокує непідписаний інсталятор або стара копія компонента ще працює. Дозвольте WinRust в антивірусі, закрийте старі компоненти і спробуйте ще раз"))
    } else if low.contains("os error 32") || low.contains("being used by another process") || low.contains("sharing violation") {
        Some(t!("файл занят работающей программой: закройте компонент (или перезагрузите компьютер) и попробуйте снова",
            "the file is in use by a running program: close the component (or restart the PC) and try again",
            ja: "ファイルが実行中のプログラムに使われています: コンポーネントを閉じるか PC を再起動して再試行してください",
            pt: "o arquivo está em uso por um programa em execução: feche o componente (ou reinicie o PC) e tente de novo",
            zh: "文件被正在运行的程序占用：请关掉那个组件（或重启电脑）后再装",
            es: "el archivo está en uso por un programa en ejecución: cierra el componente (o reinicia el PC) e inténtalo de nuevo",
            de: "die Datei wird von einem laufenden Programm benutzt: Komponente schließen (oder PC neu starten) und erneut versuchen",
            fr: "le fichier est utilisé par un programme en cours : fermez le composant (ou redémarrez le PC) et réessayez",
            tr: "dosya çalışan bir program tarafından kullanılıyor: bileşeni kapatın (veya bilgisayarı yeniden başlatın) ve tekrar deneyin",
            tw: "檔案被正在執行的程式占用：請關掉那個元件（或重新啟動電腦）後再安裝",
            uk: "файл зайнятий програмою, що працює: закрийте компонент (або перезавантажте комп'ютер) і спробуйте ще раз"))
    } else if low.contains("os error 112") || low.contains("os error 39") || low.contains("not enough space") || low.contains("disk full") {
        Some(t!("на диске не хватило места: освободите место и запустите обновление ещё раз, старая версия не пострадала", "the disk ran out of space: free some space and run the update again; the old version is untouched", zh: "磁盘空间不够了：清理出空间后再运行一次更新，旧版没有受影响", tw: "磁碟空間不夠了：清理出空間後再執行一次更新，舊版沒有受影響"))
    } else if low.contains("did not answer") || low.contains("не ответил") || low.contains("没反应") || low.contains("沒反應") {
        Some(t!("помощник завис и был остановлен: разрешите WinRust в антивирусе, перезагрузите компьютер и запустите обновление ещё раз", "a helper hung and was stopped: allow WinRust in your antivirus, restart the PC and run the update again", zh: "有个辅助程序卡住被停掉了：请在杀毒软件里放行 WinRust、重启电脑后再运行一次更新", tw: "有個輔助程式卡住被停掉了：請在防毒軟體裡放行 WinRust、重新啟動電腦後再執行一次更新"))
    } else if low.contains("task ") || low.contains("0x8007") {
        Some(t!("не удалось создать задачу планировщика: на этом компьютере это может запрещать политика безопасности или антивирус. Компонент может работать без автозапуска; проверьте политику и антивирус",
            "could not create the scheduled task: a security policy or an antivirus may forbid it on this PC. The component may run without autostart; check the policy and the antivirus",
            ja: "スケジュール タスクを作成できませんでした: この PC ではセキュリティ ポリシーかウイルス対策が禁止している可能性があります。ポリシーとウイルス対策を確認してください",
            pt: "não foi possível criar a tarefa agendada: uma política de segurança ou um antivírus pode proibir isso neste PC. Verifique a política e o antivírus",
            zh: "计划任务建不出来：这台电脑的安全策略或杀毒软件可能拦了它。组件可能装上了但不会开机自启；请检查策略和杀毒软件",
            es: "no se pudo crear la tarea programada: una política de seguridad o un antivirus puede prohibirlo en este PC. Revisa la política y el antivirus",
            de: "die geplante Aufgabe konnte nicht erstellt werden: eine Sicherheitsrichtlinie oder ein Antivirenprogramm kann das auf diesem PC verbieten. Richtlinie und Antivirenprogramm prüfen",
            fr: "impossible de créer la tâche planifiée : une stratégie de sécurité ou un antivirus peut l’interdire sur ce PC. Vérifiez la stratégie et l’antivirus",
            tr: "zamanlanmış görev oluşturulamadı: bu bilgisayarda güvenlik ilkesi veya antivirüs bunu yasaklıyor olabilir. İlkeyi ve antivirüsü kontrol edin",
            tw: "排程工作建不出來：這台電腦的安全原則或防毒軟體可能攔了它。元件可能裝上了但不會開機自啟；請檢查原則和防毒軟體",
            uk: "не вдалося створити завдання планувальника: на цьому комп'ютері це може забороняти політика безпеки або антивірус. Перевірте політику й антивірус"))
    } else {
        None
    };
    match hint {
        Some(h) => format!("{h} ({e})"),
        None => e.to_string(),
    }
}
