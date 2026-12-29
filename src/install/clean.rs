//! Clean update: before the picked components are installed again, the old installation is
//! removed whole — each component's own uninstall (its task, IFEO takeover and journal
//! replay), then a sweep of its folder, Start Menu shortcuts, guardian tasks and any IFEO
//! Debugger still pointing at us. Settings (%APPDATA%\WinRust) stay unless the user
//! ticked "also clear settings". Keys a PC refuses an elevated admin on (Winlogon/IFEO) are
//! taken over first (regfix.rs) and writability is probed before anything is touched; a
//! system value that still refuses restoring is a plain warning, not a stop, because the
//! reinstall rewrites it (aborting on it was the regression that made later versions fail
//! to install on such PCs). Other removal failures stop whole before folders are deleted.
//! Full removal
//! (`rollback`) shares the same sweep for whatever its uninstalls left behind.
use crate::*;

/// Start Menu shortcuts, guardian tasks and IFEO takeovers a component may leave behind.
fn orphans(name: &str) -> (&'static [&'static str], &'static [&'static str], &'static [&'static str]) {
    match name {
        "rust-search" => (&[], &["rs-launcher"], &["SearchHost.exe"]),
        "rtaskmgr-win32" => (&["Task manager"], &["rtaskmgr"], &["taskmgr.exe"]),
        "topbar" => (&[], &["topbar", "reshell"], &[]),
        "rust-explorer" => (&["Rust Explorer"], &["rs-overlay"], &[]),
        "wiztree" => (&["WinRust Disk"], &[], &[]),
        "photoview" => (&["Photo viewer"], &[], &[]),
        "rust-settings" => (&["WinRust Settings"], &[], &[]),
        "rust-shortcuts" => (&["WinRust Shortcuts"], &[], &[]),
        "rust-explorer-app" => (&["WinRust Explorer"], &[], &[]),
        "rust-store" => (&["WinRust Store"], &[], &[]),
        "debloat" => (&[], &[r"\WinRust\Update apps"], &[]),
        _ => (&[], &[], &[]),
    }
}

/// Removes orphan shortcuts/tasks/IFEO values of `names`; returns one plain line per failure.
pub(crate) fn sweep_orphans(names: &[&str]) -> Vec<String> {
    let mut errs = Vec::new();
    for name in names {
        let (lnks, tasks, ifeos) = orphans(name);
        for lnk in lnks {
            for p in [start_lnk(lnk), legacy_start_lnk(lnk)] {
            if p.exists() && fs::remove_file(&p).is_err() {
                errs.push(tf!("не удалось удалить ярлык {lnk}", "could not delete the {lnk} shortcut", ja: "ショートカット {lnk} を削除できませんでした", pt: "não foi possível excluir o atalho {lnk}", zh: "没能删掉快捷方式 {lnk}", es: "no se pudo eliminar el acceso directo {lnk}", de: "Verknüpfung {lnk} konnte nicht gelöscht werden", fr: "impossible de supprimer le raccourci {lnk}", tr: "{lnk} kısayolu silinemedi", tw: "沒能刪掉捷徑 {lnk}", uk: "не вдалося видалити ярлик {lnk}"));
            }
            }
        }
        for task in tasks {
            let _ = crate::task::stop(task);
            // already gone is fine; a task that still exists afterwards is a real leftover
            if crate::task::delete(task).is_err() && crate::task::exists(task) {
                errs.push(tf!("не удалось удалить задачу {task}", "could not delete the {task} task", zh: "没能删掉计划任务 {task}", tw: "沒能刪掉排程工作 {task}"));
            }
        }
        // self-made leftovers the table cannot name one by one: per-drive search tasks and Run-key entries
        let run_names: &[&str] = match *name {
            "rust-search" => { crate::task::stop_delete_prefix("rs-search-"); &["rs-launcher"] }
            "topbar" => &["topbar", "reshell"],
            "rust-explorer" => &["rs-overlay"],
            "rust-settings" => &["WinRustNightLight", "WinRustWallpaper"],
            _ => &[],
        };
        for v in run_names {
            let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
            if reg_str(key, v).is_some() {
                if let Err(e) = run("reg", &["delete", key, "/v", v, "/f"]) {
                    if reg_str(key, v).is_some() {
                        errs.push(tf!("не удалось убрать автозапуск {v}: {e}", "could not remove the {v} startup entry: {e}", zh: "没能去掉开机自启项 {v}：{e}", tw: "沒能去掉開機自啟項目 {v}：{e}"));
                    }
                }
            }
        }
        for exe in ifeos {
            let key = format!(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\{exe}");
            // only ours: a Debugger pointing into a WinRust component folder
            let ours = reg_str(&key, "Debugger").is_some_and(|d| {
                let d = d.to_lowercase();
                ["rs-search", "rtaskmgr", "wintools"].iter().any(|dir| d.contains(&format!(r"\{dir}\")))
            });
            if ours && !elevated() {
                errs.push(tf!("{exe} 的旧管理员接管还在（可选：以管理员身份运行 WinRust 清掉）", "the old administrator takeover of {exe} is still there (optional: run WinRust as administrator to remove it)", zh: "{exe} 的旧管理员接管还在（可选：以管理员身份运行 WinRust 清掉）", tw: "{exe} 的舊管理員接管還在（可選：以系統管理員身分執行 WinRust 清掉）"));
            } else if ours {
                if let Err(e) = run("reg", &["delete", &key, "/v", "Debugger", "/f"]) {
                    errs.push(tf!("не удалось убрать перехват {exe} в реестре: {e}", "could not remove the {exe} takeover in the registry: {e}", ja: "レジストリの {exe} の置き換えを外せませんでした: {e}", pt: "não foi possível remover a substituição de {exe} no registro: {e}", zh: "没能去掉注册表里对 {exe} 的接管：{e}", es: "no se pudo quitar la sustitución de {exe} en el registro: {e}", de: "Übernahme von {exe} in der Registrierung konnte nicht entfernt werden: {e}", fr: "impossible de retirer le remplacement de {exe} dans le registre : {e}", tr: "kayıt defterindeki {exe} devralması kaldırılamadı: {e}", tw: "沒能去掉登錄檔裡對 {exe} 的接管：{e}", uk: "не вдалося прибрати перехоплення {exe} у реєстрі: {e}"));
                }
            }
        }
        if *name == "wintools" {
            for exe in winrust_common::assoc::WT_REPLACES {
                let key = format!(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\{exe}");
                if reg_str(&key, "Debugger").is_some_and(|d| d.to_lowercase().contains("wintools.exe")) {
                    let _ = run("reg", &["delete", &key, "/v", "Debugger", "/f"]);
                }
            }
        }
    }
    errs
}

/// Fully removes the picked components' old installation before an update installs them
/// again. `wipe_settings` also clears %APPDATA%\WinRust (every setting back to default).
pub(crate) fn clean_old(picked: &[usize], wipe_settings: bool) -> Result<(), String> {
    init_soft();
    // Probe first: the probe itself takes ownership of a hardened key (regfix.rs), so a PC
    // that refused an elevated admin is fixed here. A key that still refuses is a warning,
    // not a stop: the early versions installed fine on such PCs because restoring a system
    // value (AutoRestartShell, an IFEO Debugger) was soft, and the reinstall rewrites those
    // very values anyway. Aborting here was the regression that left later versions
    // uninstallable on those PCs while the old version stayed put.
    if !elevated() {
        let _ = optional_admin("old administrator installation cleanup");
    }
    for &i in picked {
        if !elevated() { break; }
        let keys: Vec<String> = match PLUGINS[i].name {
            "rust-explorer" => vec![WINLOGON_KEY.into(), RX_STATE.into()],
            "rtaskmgr-win32" => vec![TM_KEY.into(), TM_STATE.into()],
            "rust-search" => vec![SH_KEY.into(), STATE.into()],
            "wintools" => winrust_common::assoc::WT_REPLACES.iter()
                .map(|e| format!(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\{e}"))
                .collect(),
            _ => vec![],
        };
        for key in keys {
            if let Err(e) = probe_hklm(&key) {
                WARN.lock().unwrap().push(tf!("реестр {key} отказал в записи ({e}): обновление продолжено, значение перепишет новая установка",
                    "the registry key {key} refused writing ({e}): the update continued, the new installation rewrites the value",
                    zh: "注册表 {key} 拒绝写入（{e}）：更新继续，新版会重写该值",
                    tw: "登錄檔 {key} 拒絕寫入（{e}）：更新繼續，新版會重寫該值"));
            }
        }
    }
    let mut errs: Vec<String> = Vec::new();
    // guardians down before anything is removed, or they respawn the old copy mid-clean and
    // it stands beside the new one afterwards (two bars, two islands)
    for &i in picked {
        let (_, tasks, _) = orphans(PLUGINS[i].name);
        for task in tasks {
            let _ = crate::task::stop(task);
        }
        if PLUGINS[i].name == "topbar" {
            // rs-shell's overlay respawns the bar in ~6 s even with its task gone; the
            // reinstall's bar_install starts it again over the new copy
            let _ = crate::task::stop("rs-overlay");
            let _ = run("taskkill", &["/f", "/im", "rs-shell.exe"]);
        }
    }
    // reverse install order, like rollback: rust-explorer before topbar
    for &i in picked.iter().rev() {
        if crate::ui::CANCEL.load(Relaxed) {
            return Err(t!("отменено пользователем во время удаления старой установки: часть компонентов уже удалена, запустите обновление ещё раз, чтобы довести до конца",
                "cancelled by the user while the old installation was being removed: some components are already gone, run the update again to finish it",
                zh: "用户在移除旧安装时取消了：部分组件已移除，请再运行一次更新把它装完",
                tw: "使用者在移除舊安裝時取消了：部分元件已移除，請再執行一次更新把它裝完").into());
        }
        let p = &PLUGINS[i];
        log(&format!("clean update: removing {}", p.name));
        if (p.installed)() || leftovers(p.name) {
            if let Some((_, uninst)) = p.actions {
                if let Err(e) = uninst() {
                    // Access denied while restoring a system value must not strand the
                    // update: the old files/tasks still go, and the reinstall rewrites
                    // that value. Anything else still stops whole before folders go.
                    if access_denied(&e) {
                        WARN.lock().unwrap().push(format!("{}: {e}", p.name));
                    } else {
                        errs.push(format!("{}: {e}", p.name));
                    }
                }
            }
        }
    }
    let names: Vec<&str> = picked.iter().map(|&i| PLUGINS[i].name).collect();
    for e in sweep_orphans(&names) {
        if access_denied(&e) {
            WARN.lock().unwrap().push(e);
        } else {
            errs.push(e);
        }
    }
    if !errs.is_empty() {
        // Stop before deleting folders/settings: a takeover that could not be removed must
        // never point at a deleted exe, and the old copy stays retryable as a whole.
        return Err(not_removed(&errs));
    }
    let mut dirs: Vec<PathBuf> = names.iter().filter_map(|n| component_dir(n)).collect();
    dirs.extend(names.iter().filter_map(|n| legacy_component_dir(n)));
    for left in sweep_dirs(&dirs) {
        if !elevated() && Path::new(&left).starts_with(legacy_base()) {
            let _ = optional_admin(&left);
        } else {
            errs.push(tf!("не удалось удалить папку {left}: перезагрузите компьютер и попробуйте снова", "could not delete the folder {left}: restart the PC and try again", ja: "フォルダー {left} を削除できませんでした。PC を再起動して再試行してください", pt: "não foi possível excluir a pasta {left}: reinicie o PC e tente de novo", zh: "没能删掉文件夹 {left}：请重启电脑后再试", es: "no se pudo eliminar la carpeta {left}: reinicia el PC e inténtalo de nuevo", de: "Ordner {left} konnte nicht gelöscht werden: PC neu starten und erneut versuchen", fr: "impossible de supprimer le dossier {left} : redémarrez le PC et réessayez", tr: "{left} klasörü silinemedi: bilgisayarı yeniden başlatıp tekrar deneyin", tw: "沒能刪掉資料夾 {left}：請重新啟動電腦後再試", uk: "не вдалося видалити папку {left}: перезавантажте комп'ютер і спробуйте ще раз"));
        }
    }
    if wipe_settings {
        // the bar's own settings live in the user's %APPDATA% (topbar-*.txt: island offset,
        // all-screens mirrors, style…): a clean install that keeps them is not clean, and a
        // stale island offset/mirror setting is exactly what a second island looks like
        if let Some(ra) = user_roaming_appdata() {
            if let Ok(entries) = fs::read_dir(&ra) {
                for e in entries.flatten() {
                    let name = e.file_name().to_string_lossy().to_lowercase();
                    if (name.starts_with("topbar-") || name == "side.txt") && name.ends_with(".txt") && fs::remove_file(e.path()).is_err() && e.path().exists() {
                        errs.push(tf!("не удалось очистить настройки в {}", "could not clear the settings in {}", zh: "没能清除 {} 里的设置", tw: "沒能清除 {} 裡的設定", ra.display()));
                    }
                }
            }
        }
        for settings in [winrust_common::install::data_dir().unwrap_or_else(|| program_data().join("WinRust")), program_data().join("WinRust")] {
        if settings.is_dir() && fs::remove_dir_all(&settings).is_err() && settings.is_dir() {
            if !elevated() && settings.starts_with(program_data()) {
                let _ = optional_admin(&settings.display().to_string());
                continue;
            }
            errs.push(tf!("не удалось очистить настройки в {}", "could not clear the settings in {}", ja: "{} の設定を消去できませんでした", pt: "não foi possível limpar as configurações em {}", zh: "没能清除 {} 里的设置", es: "no se pudo borrar la configuración en {}", de: "Einstellungen in {} konnten nicht gelöscht werden", fr: "impossible d’effacer les réglages dans {}", tr: "{} içindeki ayarlar temizlenemedi", tw: "沒能清除 {} 裡的設定", uk: "не вдалося очистити налаштування у {}", settings.display()));
        }
        }
    }
    if errs.is_empty() {
        log(&format!("clean update: removed {} first{}", names.join(", "), if wipe_settings { ", settings cleared" } else { "" }));
        Ok(())
    } else {
        Err(not_removed(&errs))
    }
}

/// The plain reason a clean update stopped: the old installation was not removed completely.
fn not_removed(errs: &[String]) -> String {
    let errs = errs.join("; ");
    log(&format!("clean update stopped, old installation not fully removed: {errs}"));
    tf!("старую установку не удалось убрать полностью, обновление остановлено, ничего нового не установлено: {errs}. Запустите установщик от имени администратора, разрешите WinRust в антивирусе, перезагрузите компьютер и попробуйте снова",
        "the old installation could not be removed completely, so the update stopped and nothing new was installed: {errs}. Run the installer as administrator, allow WinRust in your antivirus, restart the PC and try again",
        ja: "旧インストールを完全に削除できなかったため、更新を停止し、新しいものは何もインストールされていません: {errs}。管理者として実行し、ウイルス対策で WinRust を許可し、PC を再起動して再試行してください",
        pt: "a instalação antiga não pôde ser removida por completo, a atualização parou e nada novo foi instalado: {errs}. Execute como administrador, permita o WinRust no antivírus, reinicie o PC e tente de novo",
        zh: "旧安装没能完全移除，更新已停止，没有安装任何新东西：{errs}。请右键以管理员身份运行、在杀毒软件里放行 WinRust、重启电脑后再更新",
        es: "la instalación antigua no se pudo quitar por completo, la actualización se detuvo y no se instaló nada nuevo: {errs}. Ejecuta como administrador, permite WinRust en el antivirus, reinicia el PC e inténtalo de nuevo",
        de: "die alte Installation konnte nicht vollständig entfernt werden, das Update wurde gestoppt und nichts Neues installiert: {errs}. Als Administrator ausführen, WinRust im Antivirenprogramm erlauben, PC neu starten und erneut versuchen",
        fr: "l’ancienne installation n’a pas pu être entièrement supprimée, la mise à jour s’est arrêtée et rien de nouveau n’a été installé : {errs}. Lancez en administrateur, autorisez WinRust dans l’antivirus, redémarrez le PC et réessayez",
        tr: "eski kurulum tamamen kaldırılamadı, güncelleme durduruldu ve yeni bir şey kurulmadı: {errs}. Yönetici olarak çalıştırın, antivirüste WinRust'a izin verin, bilgisayarı yeniden başlatıp tekrar deneyin",
        tw: "舊安裝沒能完全移除，更新已停止，沒有安裝任何新東西：{errs}。請右鍵以系統管理員身分執行、在防毒軟體裡放行 WinRust、重新啟動電腦後再更新",
        uk: "стару установку не вдалося прибрати повністю, оновлення зупинено і нічого нового не встановлено: {errs}. Запустіть від імені адміністратора, дозвольте WinRust в антивірусі, перезавантажте комп'ютер і спробуйте ще раз")
}
