use super::*;
use winrust_common::assoc::{PV_APP, PV_EXTS, PV_PROG, RR_APP, RR_EXTS, RR_PROG};

pub(crate) fn st_install() -> Result<(), String> {
    let r = tool_install("rust-settings.exe", &st_dir(), Some("WinRust Settings")).and_then(|_| tool_install("rs-wallpaper.exe", &st_dir(), None));
    // the update ended a playing video wallpaper: start it again (it exits at once when none is chosen)
    let player = st_dir().join("rs-wallpaper.exe");
    if player.is_file() {
        let _ = winrust_common::launch::executable_args(&player, &[]);
    }
    // replacing the exe ended the night-light helper (same exe), and the filter then went away for good at the next game or
    // sleep. Only while it is on: a helper started with the filter off puts neutral colours over a calibrated screen.
    let exe = st_dir().join("rust-settings.exe");
    if exe.is_file() && reg_dword(r"HKCU\Software\WinRust\NightLight", "Kelvin").is_some_and(|k| k > 0) {
        let _ = winrust_common::launch::executable_args(&exe, &["--nightlight"]);
        // a clean update swept the Run value: write it back or the filter dies at reboot
        let _ = run("reg", &["add", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "WinRustNightLight", "/t", "REG_SZ", "/d", &format!("\"{}\" --nightlight", exe.display()), "/f"]);
    }
    if player.is_file() && winrust_common::live_wallpaper::Live::load().active() {
        let _ = run("reg", &["add", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "WinRustWallpaper", "/t", "REG_SZ", "/d", &format!("\"{}\"", player.display()), "/f"]);
    }
    // Desktop Display settings / Personalize must open our settings, not native: write the
    // per-user verb override here too (a clean update sweeps it and the explorer process
    // that used to rewrite it starts before rust-settings exists).
    if exe.is_file() {
        for (verb, page) in [("Display", "display"), ("Personalize", "personalization")] {
            let key = format!(r"HKCU\Software\Classes\DesktopBackground\Shell\{verb}\command");
            let cmd = format!("\"{}\" {page}", exe.display());
            let _ = run("reg", &["add", &key, "/ve", "/t", "REG_SZ", "/d", &cmd, "/f"]);
            let _ = run("reg", &["add", &key, "/v", "DelegateExecute", "/t", "REG_SZ", "/d", "", "/f"]);
        }
    }
    r
}

pub(crate) fn st_uninstall() -> Result<(), String> {
    i18n::proc::kill_exe(&st_dir().join("rs-wallpaper.exe"));
    let _ = run("reg", &["delete", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "WinRustWallpaper", "/f"]);
    tool_remove("rust-settings.exe", &st_dir(), Some("WinRust Settings")); // also ends the night-light helper (same exe)
    // what the night-light switch left for the user: its autostart value and its setting
    let _ = run("reg", &["delete", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "WinRustNightLight", "/f"]);
    let _ = run("reg", &["delete", r"HKCU\Software\WinRust\NightLight", "/f"]);
    // right-click menu entries turned off in Settings (data "WinRust") come back; the user's own blocks stay
    let blocked = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked";
    if let Ok(list) = out("reg", &["query", blocked, "/f", "WinRust", "/d", "/e"]) {
        for id in list.lines().filter_map(|l| l.split_whitespace().next()).filter(|id| id.starts_with('{')) {
            let _ = run("reg", &["delete", blocked, "/v", id, "/f"]);
        }
    }
    Ok(())
}

pub(crate) fn ks_install() -> Result<(), String> {
    tool_install("rust-shortcuts.exe", &ks_dir(), Some("WinRust Shortcuts"))
}

pub(crate) fn ks_uninstall() -> Result<(), String> {
    tool_remove("rust-shortcuts.exe", &ks_dir(), Some("WinRust Shortcuts"));
    Ok(())
}

/// rust-explorer as a plain file manager next to the Windows taskbar (#196): nothing replaced, no topbar needed.
/// The copy has its own name: installing or removing it must not end the rust-explorer that is the shell.
pub(crate) fn files_dir() -> PathBuf {
    install_base().join("winrust-files")
}

pub(crate) const FILES_EXE: &str = "rs-files.exe";

pub(crate) fn files_install() -> Result<(), String> {
    with_payload(&["rust-explorer.exe"], |d| {
        let dst = files_dir().join(FILES_EXE);
        i18n::proc::kill_exe(&dst);
        fs::create_dir_all(files_dir()).map_err(|e| e.to_string())?;
        put(&d.join("rust-explorer.exe"), &dst)?;
        soft("WinRust Explorer", shortcut(&start_lnk("WinRust Explorer"), &dst, ""));
        Ok(())
    })
}

pub(crate) fn files_uninstall() -> Result<(), String> {
    tool_remove(FILES_EXE, &files_dir(), Some("WinRust Explorer"));
    Ok(())
}

/// Also moves an old install out of the real WizTree's folder: the shortcut then points at the new place.
pub(crate) fn wz_install() -> Result<(), String> {
    tool_install("wiztree.exe", &wz_dir(), Some("WinRust Disk"))?;
    wz_drop_old();
    Ok(())
}

pub(crate) fn wz_uninstall() -> Result<(), String> {
    tool_remove("wiztree.exe", &wz_dir(), Some("WinRust Disk"));
    wz_drop_old();
    Ok(())
}

/// "Open with" entry and a Default apps entry; the default itself stays the user's choice (Windows does not allow setting it from code).
pub(crate) fn pv_install() -> Result<(), String> {
    tool_install("photoview.exe", &pv_dir(), Some("Photo viewer"))?;
    let exe = pv_dir().join("photoview.exe").display().to_string().replace('\\', r"\\");
    let mut reg = format!(
        "Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\Software\\Classes\\{PV_PROG}]\r\n@=\"Picture\"\r\n\r\n[HKEY_CURRENT_USER\\Software\\Classes\\{PV_PROG}\\shell\\open\\command]\r\n@=\"\\\"{exe}\\\" \\\"%1\\\"\"\r\n\r\n\
         [HKEY_CURRENT_USER\\Software\\WinRust\\PhotoView\\Capabilities]\r\n\"ApplicationName\"=\"{PV_APP}\"\r\n\"ApplicationDescription\"=\"Fast picture viewer\"\r\n\r\n[HKEY_CURRENT_USER\\Software\\WinRust\\PhotoView\\Capabilities\\FileAssociations]\r\n"
    );
    for e in PV_EXTS {
        reg += &format!("\".{e}\"=\"{PV_PROG}\"\r\n");
    }
    reg += &format!("\r\n[HKEY_CURRENT_USER\\Software\\RegisteredApplications]\r\n\"{PV_APP}\"=\"SOFTWARE\\\\WinRust\\\\PhotoView\\\\Capabilities\"\r\n");
    for e in PV_EXTS {
        reg += &format!("\r\n[HKEY_CURRENT_USER\\Software\\Classes\\.{e}\\OpenWithProgids]\r\n\"{PV_PROG}\"=hex(0):\r\n");
    }
    // the .reg lives next to the per-user exe, not %TEMP%
    let f = pv_dir().join("register.reg");
    fs::write(&f, reg).map_err(|e| format!("{}: {e}", f.display()))?;
    let r = run("reg", &["import", &f.display().to_string()]);
    let _ = fs::remove_file(&f);
    r
}

pub(crate) fn pv_uninstall() -> Result<(), String> {
    for root in [r"HKCU\Software", r"HKLM\SOFTWARE"] {
        if root.starts_with("HKLM") && !elevated() {
            let _ = optional_admin("Photo viewer legacy registration");
            continue;
        }
        for e in PV_EXTS {
            let _ = run("reg", &["delete", &format!(r"{root}\Classes\.{e}\OpenWithProgids"), "/v", PV_PROG, "/f"]);
        }
        let _ = run("reg", &["delete", &format!(r"{root}\RegisteredApplications"), "/v", PV_APP, "/f"]);
        let _ = run("reg", &["delete", &format!(r"{root}\Classes\{PV_PROG}"), "/f"]);
        let _ = run("reg", &["delete", &format!(r"{root}\WinRust\PhotoView"), "/f"]);
    }
    tool_remove("photoview.exe", &pv_dir(), Some("Photo viewer"));
    Ok(())
}

/// Installing = applying: debloat.exe --apply writes an undo file first, uninstalling plays it back.
pub(crate) fn db_install() -> Result<(), String> {
    tool_install("debloat.exe", &db_dir(), None)?;
    out(&db_dir().join("debloat.exe").display().to_string(), &["--apply"]).map(|_| ())
}

pub(crate) fn db_uninstall() -> Result<(), String> {
    let exe = db_dir().join("debloat.exe");
    if exe.is_file() {
        out(&exe.display().to_string(), &["--undo"])?; // on failure the exe and the undo file stay, so it can be repeated
    }
    tool_remove("debloat.exe", &db_dir(), None);
    Ok(())
}

/// Installing = removing: purge.exe --apply deletes the bundled apps and telemetry tasks FOR GOOD. Uninstalling only deletes
/// purge.exe itself; there is nothing to put back. OneDrive and Edge are not part of it (`purge.exe --apply --onedrive --edge`).
pub(crate) fn pu_install() -> Result<(), String> {
    let update = pu_dir().join("purge.exe").is_file();
    tool_install("purge.exe", &pu_dir(), None)?;
    // an update only replaces the exe: removing apps again would take the ones the person has reinstalled since
    if !update {
        // Windows refuses some apps on some builds (#296). What is gone is gone: a rollback would only take purge.exe away
        soft("purge", out(&pu_dir().join("purge.exe").display().to_string(), &["--apply"]).map(|_| ()));
    }
    Ok(())
}

pub(crate) fn pu_uninstall() -> Result<(), String> {
    tool_remove("purge.exe", &pu_dir(), None);
    Ok(())
}

/// The Rust app store: one exe and a Start menu shortcut, nothing in Windows changes.
pub(crate) fn store_install() -> Result<(), String> {
    tool_install("rust-store.exe", &store_dir(), Some("WinRust Store"))
}

pub(crate) fn store_uninstall() -> Result<(), String> {
    tool_remove("rust-store.exe", &store_dir(), Some("WinRust Store"));
    Ok(())
}

/// RustRAR (optional, never part of "install everything"): one exe, a Start menu shortcut,
/// "Open with" for archives and right-click verbs. Nothing is made the default: double-click
/// opens RustRAR only if the user picks it in Default apps. RAR is extract-only (the format
/// is proprietary); creating is ZIP/7z from the menu, TAR/TAR.GZ from the command line.
pub(crate) fn rr_install() -> Result<(), String> {
    tool_install("rustrar.exe", &rr_dir(), Some("WinRust RustRAR"))?;
    let exe = rr_dir().join("rustrar.exe").display().to_string().replace('\\', r"\\");
    let cmd = |args: &str| format!(r#"@="\"{exe}\" {args} \"%1\"""#);
    let mut reg = format!(
        "Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\Software\\Classes\\{RR_PROG}]\r\n@=\"Archive\"\r\n\r\n[HKEY_CURRENT_USER\\Software\\Classes\\{RR_PROG}\\DefaultIcon]\r\n@=\"{exe},0\"\r\n\r\n[HKEY_CURRENT_USER\\Software\\Classes\\{RR_PROG}\\shell\\open\\command]\r\n{}\r\n\r\n[HKEY_CURRENT_USER\\Software\\WinRust\\RustRAR\\Capabilities]\r\n\"ApplicationName\"=\"{RR_APP}\"\r\n\"ApplicationDescription\"=\"Archive manager: create ZIP/7z/TAR, extract ZIP/7z/RAR/TAR\"\r\n\r\n[HKEY_CURRENT_USER\\Software\\WinRust\\RustRAR\\Capabilities\\FileAssociations]\r\n",
        cmd("")
    );
    for e in RR_EXTS {
        reg += &format!("\".{e}\"=\"{RR_PROG}\"\r\n");
    }
    reg += &format!("\r\n[HKEY_CURRENT_USER\\Software\\RegisteredApplications]\r\n\"{RR_APP}\"=\"SOFTWARE\\\\WinRust\\\\RustRAR\\\\Capabilities\"\r\n");
    for e in RR_EXTS {
        reg += &format!("\r\n[HKEY_CURRENT_USER\\Software\\Classes\\.{e}\\OpenWithProgids]\r\n\"{RR_PROG}\"=hex(0):\r\n");
    }
    // One verb table for install, uninstall and the clean sweep, so they cannot drift.
    for (key, label, args) in rr_verbs() {
        reg += &format!("\r\n[HKEY_CURRENT_USER\\Software\\Classes\\{key}]\r\n@=\"{label}\"\r\n\"Icon\"=\"{exe},0\"\r\n\r\n[HKEY_CURRENT_USER\\Software\\Classes\\{key}\\command]\r\n{}\r\n", cmd(args));
    }
    let f = rr_dir().join("register.reg");
    fs::write(&f, reg).map_err(|e| format!("{}: {e}", f.display()))?;
    let r = run("reg", &["import", &f.display().to_string()]);
    let _ = fs::remove_file(&f);
    r
}

/// (registry key under HKCU\Software\Classes, menu label, rustrar arguments).
/// A plain shell verb is invoked once per selected file, so compressing a multi-selection
/// makes one archive per file; packing several into one is `--pack` on the command line.
fn rr_verbs() -> Vec<(String, &'static str, &'static str)> {
    let open = t!("Открыть в RustRAR", "Open with RustRAR", zh: "用 RustRAR 打开", tw: "用 RustRAR 開啟");
    let here = t!("Распаковать сюда (RustRAR)", "Extract here (RustRAR)", zh: "解压到此处（RustRAR）", tw: "解壓縮到此處（RustRAR）");
    let folder = t!("Распаковать в папку (RustRAR)", "Extract to folder (RustRAR)", zh: "解压到文件夹（RustRAR）", tw: "解壓縮到資料夾（RustRAR）");
    let zip = t!("Сжать в ZIP (RustRAR)", "Compress to ZIP (RustRAR)", zh: "压缩为 ZIP（RustRAR）", tw: "壓縮為 ZIP（RustRAR）");
    let seven = t!("Сжать в 7z (RustRAR)", "Compress to 7z (RustRAR)", zh: "压缩为 7z（RustRAR）", tw: "壓縮為 7z（RustRAR）");
    let mut verbs = Vec::new();
    for e in RR_EXTS {
        for (verb, label, args) in [("WinRustOpen", open, ""), ("WinRustExtractHere", here, "--extract-here"), ("WinRustExtractToFolder", folder, "--extract-to-folder")] {
            verbs.push((format!(r"SystemFileAssociations\.{e}\shell\{verb}"), label, args));
        }
    }
    for root in ["*", "Directory"] {
        verbs.push((format!(r"{root}\shell\WinRustCompressZip"), zip, "--compress-zip"));
        verbs.push((format!(r"{root}\shell\WinRustCompress7z"), seven, "--compress-7z"));
    }
    verbs
}

/// Deletes every registry entry `rr_install` wrote, through the caller's deleter
/// (uninstall ignores failures, the clean sweep reports them).
pub(crate) fn rr_sweep(del: &mut dyn FnMut(&str, Option<&str>)) {
    for (key, _, _) in rr_verbs() {
        del(&format!(r"HKCU\Software\Classes\{key}"), None);
    }
    for e in RR_EXTS {
        del(&format!(r"HKCU\Software\Classes\.{e}\OpenWithProgids"), Some(RR_PROG));
    }
    del(r"HKCU\Software\RegisteredApplications", Some(RR_APP));
    del(&format!(r"HKCU\Software\Classes\{RR_PROG}"), None);
    del(r"HKCU\Software\WinRust\RustRAR", None);
}

pub(crate) fn rr_uninstall() -> Result<(), String> {
    rr_sweep(&mut |key, value| {
        let mut args = vec!["delete", key];
        if let Some(v) = value {
            args.extend(["/v", v]);
        }
        args.push("/f");
        let _ = run("reg", &args);
    });
    tool_remove("rustrar.exe", &rr_dir(), Some("WinRust RustRAR"));
    Ok(())
}

/// Dual panels (DNR, optional, never part of "install everything"): the panel itself lives
/// in the file manager; this component is its key and launcher, so without it the explorer
/// stays single-pane and removing it takes the second pane away again.
pub(crate) fn dnr_install() -> Result<(), String> {
    tool_install("dnr.exe", &dnr_dir(), Some("WinRust DNR"))?;
    // Folder right-click verb, same HKCU pattern as the archive manager.
    let exe = dnr_dir().join("dnr.exe").display().to_string().replace('\\', r"\\");
    let label = t!("Открыть в двух панелях (DNR)", "Open in dual panels (DNR)", zh: "用 DNR 双栏打开", tw: "用 DNR 雙欄開啟");
    let reg = format!(
        "Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\Software\\Classes\\Directory\\shell\\WinRustDnr]\r\n@=\"{label}\"\r\n\"Icon\"=\"{exe},0\"\r\n\r\n[HKEY_CURRENT_USER\\Software\\Classes\\Directory\\shell\\WinRustDnr\\command]\r\n@=\"\\\"{exe}\\\" \\\"%1\\\"\"\r\n"
    );
    let f = dnr_dir().join("register.reg");
    fs::write(&f, reg).map_err(|e| format!("{}: {e}", f.display()))?;
    let r = run("reg", &["import", &f.display().to_string()]);
    let _ = fs::remove_file(&f);
    if !any_component_file(r"rust-explorer\rust-explorer.exe") && !any_component_file(r"winrust-files\rs-files.exe") {
        soft("dnr", Err(t!("файловый менеджер ещё не установлен: две панели появятся, когда он будет", "the file manager is not installed yet: the dual panels come with it", zh: "还没装文件管理器插件：装了它双栏才有", tw: "還沒裝檔案管理員插件：裝了它雙欄才有").to_string()));
    }
    r
}

pub(crate) fn dnr_uninstall() -> Result<(), String> {
    let _ = run("reg", &["delete", r"HKCU\Software\Classes\Directory\shell\WinRustDnr", "/f"]);
    tool_remove("dnr.exe", &dnr_dir(), Some("WinRust DNR"));
    // Panel state goes with the plugin: reinstalling starts from defaults, and an explorer
    // that is open right now drops back to one pane on its next tick.
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let _ = fs::remove_file(PathBuf::from(appdata).join("rust-explorer").join("dnr.txt"));
    }
    Ok(())
}

