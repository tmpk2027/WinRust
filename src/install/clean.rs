//! Clean update: before the picked components are installed again, the old installation is
//! removed whole — each component's own uninstall (its task, IFEO takeover and journal
//! replay), then a sweep of its folder, Start Menu shortcuts, guardian tasks and any IFEO
//! Debugger still pointing at us. Settings (%APPDATA%\WinRust) stay unless the user
//! ticked "also clear settings". Keys a PC refuses an elevated admin on (Winlogon/IFEO) are
//! taken over first (regfix.rs) and writability is probed before anything is touched.
//! Removal is preparation, not the goal: every removal failure is a plain warning and
//! the reinstall goes ahead and rewrites files, tasks and registry values in place.
//! Aborting here was the regression that made later versions fail to install on some
//! PCs while the old copy was already half-removed and nothing new was installed.
//! Only the user's own Cancel stops a clean update.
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
        "rustrar" => (&["WinRust RustRAR"], &[], &[]),
        "dnr" => (&["WinRust DNR"], &[], &[]),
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
            "rust-search" => { crate::task::stop_delete_prefix("rs-search-"); &["rs-launcher", "rs-search"] }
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

/// Registry residue of the named components, after their own uninstall has restored the
/// system values it borrowed (so the backups in the state keys are no longer needed and
/// the reinstall captures fresh ones): state keys, folder verbs and shell values still
/// pointing at us, App Paths and Open-with registrations. Shared keys are only touched
/// when the value still points at a WinRust component. User settings are NOT residue and
/// stay: the rs-shell switches (ReplaceExplorer/NativeDesktop), KeepWindowsSearch, the
/// Night Light level and everything under %APPDATA%\\WinRust (wipe_settings clears those
/// separately). Personal files are never touched here. HKLM parts need the optional
/// administrator run; without it they are a plain note, not a failure of the update.
pub(crate) fn sweep_registry(names: &[&str]) -> Vec<String> {
    let mut errs = Vec::new();
    let del = |key: &str, value: Option<&str>, errs: &mut Vec<String>| {
        if key.to_ascii_uppercase().starts_with(r"HKLM\") && !elevated() {
            let _ = optional_admin(key);
            return;
        }
        let mut a = vec!["delete", key];
        if let Some(v) = value { a.extend(["/v", v]); }
        a.push("/f");
        if run("reg", &a).is_err() && winrust_common::reg::get_text(key, value.unwrap_or("")).is_some() {
            errs.push(tf!("没能清掉注册表残留 {key}", "could not clear the registry leftover {key}", zh: "没能清掉注册表残留 {key}", tw: "沒能清掉登錄檔殘留 {key}"));
        }
    };
    let ours = |key: &str, value: &str, needle: &str| {
        winrust_common::reg::get_text(key, value).is_some_and(|d| d.to_lowercase().contains(needle))
    };
    for name in names {
        match *name {
            "rust-explorer" => {
                del(RX_STATE, None, &mut errs);
                del(RX_STATE_LEGACY, None, &mut errs);
                for verb in RX_FOLDERS {
                    let cmd = format!(r"{verb}\command");
                    if ours(&cmd, "", "rust-explorer.exe") { del(verb, None, &mut errs); }
                }
                for root in [r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon", WINLOGON_KEY] {
                    if ours(root, "Shell", "rs-shell") { del(root, Some("Shell"), &mut errs); }
                }
            }
            "rust-search" => del(STATE, None, &mut errs),
            "rtaskmgr-win32" => del(TM_STATE, None, &mut errs),
            "wintools" => {
                del(r"HKCU\Software\WinRust\wintools", None, &mut errs);
                del(r"HKLM\SOFTWARE\WinRust\wintools", None, &mut errs);
                for exe in winrust_common::assoc::WT_REPLACES {
                    let key = format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
                    if ours(&key, "", "wintools") { del(&key, None, &mut errs); }
                }
                for (prog, app, _, _, exts) in winrust_common::assoc::WT_TYPES {
                    for root in [r"HKCU\Software", r"HKLM\SOFTWARE"] {
                        for e in exts {
                            del(&format!(r"{root}\Classes\.{e}\OpenWithProgids"), Some(prog), &mut errs);
                        }
                        del(&format!(r"{root}\RegisteredApplications"), Some(app), &mut errs);
                        del(&format!(r"{root}\Classes\{prog}"), None, &mut errs);
                    }
                }
            }
            "photoview" => {
                for root in [r"HKCU\Software", r"HKLM\SOFTWARE"] {
                    for e in winrust_common::assoc::PV_EXTS {
                        del(&format!(r"{root}\Classes\.{e}\OpenWithProgids"), Some(winrust_common::assoc::PV_PROG), &mut errs);
                    }
                    del(&format!(r"{root}\RegisteredApplications"), Some(winrust_common::assoc::PV_APP), &mut errs);
                    del(&format!(r"{root}\Classes\{}", winrust_common::assoc::PV_PROG), None, &mut errs);
                    del(&format!(r"{root}\WinRust\PhotoView"), None, &mut errs);
                }
            }
            "rust-settings" => {
                // desktop Display/Personalize verb overrides: only ours go, native shows through again
                for verb in ["Display", "Personalize"] {
                    let key = format!(r"HKCU\Software\Classes\DesktopBackground\Shell\{verb}");
                    if ours(&format!(r"{key}\command"), "", "rust-settings.exe") { del(&key, None, &mut errs); }
                }
            }
            "rustrar" => crate::install::rr_sweep(&mut |key, value| del(key, value, &mut errs)),
            "dnr" => del(r"HKCU\Software\Classes\Directory\shell\WinRustDnr", None, &mut errs),
            _ => {}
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
    let mut kept: Vec<&str> = Vec::new(); // folders of these stay until the reinstall overwrites them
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
                    // Never strand the update on a removal failure of any kind
                    // (registry refused, journal corrupt, helper timed out, file
                    // still held): the reinstall rewrites this component in
                    // place, and its folder is kept until then so a takeover
                    // never points at a deleted exe in between.
                    WARN.lock().unwrap().push(format!("{}: {e}", p.name));
                    kept.push(p.name);
                }
            }
        }
    }
    let names: Vec<&str> = picked.iter().map(|&i| PLUGINS[i].name).collect();
    for e in sweep_orphans(&names) {
        WARN.lock().unwrap().push(e);
    }
    // registry residue too, but only where the uninstall succeeded: a kept component's
    // state keys hold the backups its next uninstall still needs to restore system values
    let swept: Vec<&str> = names.iter().copied().filter(|n| !kept.contains(n)).collect();
    for e in sweep_registry(&swept) {
        WARN.lock().unwrap().push(e);
    }
    let mut dirs: Vec<PathBuf> = names.iter().filter(|n| !kept.contains(n)).filter_map(|n| component_dir(n)).collect();
    dirs.extend(names.iter().filter(|n| !kept.contains(n)).filter_map(|n| legacy_component_dir(n)));
    for left in sweep_dirs(&dirs) {
        if !elevated() && Path::new(&left).starts_with(legacy_base()) {
            let _ = optional_admin(&left);
        } else {
            WARN.lock().unwrap().push(tf!("папка {left} не удалена, новая установка перезапишет её на месте", "the folder {left} was not deleted; the new installation overwrites it in place", zh: "文件夹 {left} 没删掉，新版会直接覆盖它", tw: "資料夾 {left} 沒刪掉，新版會直接覆寫它"));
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
                        WARN.lock().unwrap().push(tf!("не удалось очистить настройки в {}", "could not clear the settings in {}", zh: "没能清除 {} 里的设置", tw: "沒能清除 {} 裡的設定", ra.display()));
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
            WARN.lock().unwrap().push(tf!("не удалось очистить настройки в {}", "could not clear the settings in {}", ja: "{} の設定を消去できませんでした", pt: "não foi possível limpar as configurações em {}", zh: "没能清除 {} 里的设置", es: "no se pudo borrar la configuración en {}", de: "Einstellungen in {} konnten nicht gelöscht werden", fr: "impossible d’effacer les réglages dans {}", tr: "{} içindeki ayarlar temizlenemedi", tw: "沒能清除 {} 裡的設定", uk: "не вдалося очистити налаштування у {}", settings.display()));
        }
        }
    }
    log(&format!("clean update: removed {} first{}", names.join(", "), if wipe_settings { ", settings cleared" } else { "" }));
    Ok(())
}
