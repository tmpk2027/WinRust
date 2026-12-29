//! topbar: the bottom bar instead of the taskbar, plus reshell hotkeys and the PowerShell profile block.
use super::lyrics;
use crate::*;

pub(crate) fn bar_dir() -> PathBuf {
    program_files().join("topbar")
}

/// Where the View Bar Spotify widget lives: the signed-in user's profile, so its settings.ini is writable even though the
/// installer runs elevated. None when the session user cannot be determined.
pub(crate) fn vbs_dir() -> Option<PathBuf> {
    user_local_appdata().map(|d| d.join(r"WinRust\spotify-widget"))
}

pub(crate) fn user_local_appdata() -> Option<PathBuf> {
    let sid = crate::install::session::task_sid();
    if sid.is_empty() {
        return None;
    }
    let key = format!(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\{sid}");
    reg_str(&key, "ProfileImagePath").map(PathBuf::from).map(|p| p.join("AppData").join("Local"))
}

pub(crate) fn user_roaming_appdata() -> Option<PathBuf> {
    let sid = crate::install::session::task_sid();
    if sid.is_empty() {
        return None;
    }
    let key = format!(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\{sid}");
    reg_str(&key, "ProfileImagePath").map(PathBuf::from).map(|p| p.join("AppData").join("Roaming"))
}

pub(crate) const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

// topbar.cfg next to topbar.exe (the bar re-reads it every few seconds). Missing file = OneDrive hidden.
pub(crate) fn cfg_path() -> PathBuf {
    bar_dir().join("topbar.cfg")
}

pub(crate) fn od_hidden() -> bool {
    fs::read_to_string(cfg_path()).map_or(true, |c| !c.contains("hide_onedrive=0"))
}

pub(crate) fn set_od_hidden(v: bool) -> Result<(), String> {
    fs::create_dir_all(bar_dir()).and_then(|_| fs::write(cfg_path(), format!("hide_onedrive={}\n", v as u8))).map_err(|e| e.to_string())
}

// PowerShell profile block (profile.ps1 next to this file: zoxide, grep->rg, ll->eza, cat->bat) that lives exactly as long as topbar is installed.
// Written to Windows PowerShell 5.1 and, if installed, pwsh 7 (each has its own $PROFILE).
// The profile is the signed-in user's (session.rs), also when UAC was answered with another administrator.
// $o = the profile as it is, $t = without our block, $c = the encoding to write it back with. PowerShell 5.1's Get-Content takes
// UTF-8 without a BOM for ANSI, so the file is read through .NET: UTF-8 or a BOM; anything else byte for byte as Latin-1.
pub(crate) fn ps_strip() -> String {
    format!(r"$ErrorActionPreference='Stop'; {} $c=New-Object Text.UTF8Encoding($true,$true); $o=''; if(Test-Path -LiteralPath $p){{try{{$r=New-Object IO.StreamReader($p,$c,$true); try{{$o=$r.ReadToEnd(); $c=$r.CurrentEncoding}}finally{{$r.Close()}}}}catch{{$c=[Text.Encoding]::GetEncoding(28591); $o=[IO.File]::ReadAllText($p,$c)}}}}; $t=[regex]::Replace($o,'(?s)# >>> topbar >>>.*?# <<< topbar <<<\r?\n?','');", profile_path())
}
pub(crate) const PS_BLOCK: &str = include_str!("profile.ps1");
pub(crate) const SHELLS: [&str; 2] = ["powershell", "pwsh"];

// Where scripts are not allowed (the Windows default is Restricted) a profile only prints an error in every new window, so
// there the block is not written and an earlier one is taken out. Process scope is ours, not the user's: skipped.
pub(crate) fn profile_install() -> Result<(), String> {
    let add = "New-Item -Force -ItemType Directory (Split-Path $p) | Out-Null; [IO.File]::WriteAllText($p, $t.TrimEnd() + [Environment]::NewLine + $b + [Environment]::NewLine, $c)";
    let remove = "if($t.Trim()){[IO.File]::WriteAllText($p, $t, $c)}else{Remove-Item -LiteralPath $p}";
    shells_run(&format!("{}$b=@'\n{PS_BLOCK}'@; $e=Get-ExecutionPolicy -List | Where-Object {{$_.Scope -ne 'Process' -and $_.ExecutionPolicy -ne 'Undefined'}} | Select-Object -First 1; if([string]$e.ExecutionPolicy -match '^(RemoteSigned|Unrestricted|Bypass)$'){{{add}}}elseif($o.Contains('# >>> topbar >>>')){{{remove}}}", ps_strip()))
}

pub(crate) fn profile_uninstall() -> Result<(), String> {
    // a profile without our block is left as it is; one with nothing but the block is deleted
    shells_run(&format!("{} if($t -ne $o){{if($t.Trim()){{[IO.File]::WriteAllText($p, $t, $c)}}else{{Remove-Item -LiteralPath $p}}}}", ps_strip()))
}

/// Runs `script` in every shell. Only the first (always present) can fail the call: a missing pwsh is not an error.
pub(crate) fn shells_run(script: &str) -> Result<(), String> {
    let r = run(&winrust_common::launch::system_program(SHELLS[0]), &["-NoProfile", "-Command", script]);
    let _ = run(&winrust_common::launch::system_program(SHELLS[1]), &["-NoProfile", "-Command", script]);
    r
}

/// Rusty lyrics: next to the bar. It ends at once until the user switches it on ("Rusty lyrics: on" in the search).
fn lyrics_install(payload: &Path) {
    let exe = bar_dir().join("rusty-lyrics.exe");
    let _ = run("taskkill", &["/f", "/im", "rusty-lyrics.exe"]);
    soft("rusty-lyrics", put(&payload.join("rusty-lyrics.exe"), &exe));
    if user_roaming_appdata().is_some_and(|d| lyrics::add(&d.join(r"WinRust\mods"))) {
        let _ = winrust_common::launch::program(&exe.to_string_lossy());
    }
}

/// Waits until no process with this exe name is left (a killed bar and its island are really
/// gone) before the new copy is put in place and started. Without the wait a guardian can respawn
/// the old bar during the update and the installer then starts a second one: two taskbars, two
/// islands. Bounded: a process that will not die must not hang the install.
fn wait_gone(name: &str) -> bool {
    for _ in 0..50 {
        if winrust_common::proc::pids(name).is_empty() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    winrust_common::proc::pids(name).is_empty()
}

/// Stops the guardian tasks first, then the bar itself: killing topbar while its task or
/// reshell still stands lets a guardian respawn the old copy mid-install, and the new copy
/// then starts beside it — two bars, two islands. True when no topbar process is left.
fn kill_bar() -> bool {
    // rs-shell's overlay is the fastest guardian (it respawns the bar in ~6 s, task or not):
    // it has to be down for the whole install/uninstall, and is started again at the end
    for task in ["topbar", "reshell", "rs-overlay"] {
        let _ = crate::task::stop(task);
    }
    let _ = run("taskkill", &["/f", "/im", "rs-shell.exe"]);
    let _ = run("taskkill", &["/f", "/im", "reshell.exe"]);
    for _ in 0..2 {
        let _ = run("taskkill", &["/f", "/im", "topbar.exe"]);
        if wait_gone("topbar.exe") {
            return true;
        }
    }
    false
}

/// Brings the rs-shell overlay guardian back after kill_bar stopped it (it also guards the
/// desktop, so it must not stay down until the next logon). No-op without rust-explorer.
fn restart_overlay() {
    let sh = rx_dir().join("rs-shell.exe");
    if sh.is_file() && crate::task::run("rs-overlay").is_err() {
        let _ = winrust_common::launch::executable_args(&sh, &["--overlay"]);
    }
}

pub(crate) fn bar_install() -> Result<(), String> {
    with_payload(&["topbar.exe", "rs-du.exe", "reshell.exe", "oxid-settings.exe", "view-bar-spotify.exe", "rusty-lyrics.exe"], |d| {
        fs::create_dir_all(bar_dir()).map_err(|e| e.to_string())?;
        let _ = run("taskkill", &["/f", "/im", "oxid-settings.exe"]);
        put(&d.join("oxid-settings.exe"), &bar_dir().join("oxid-settings.exe"))?;
        // View Bar Spotify: installed into the signed-in user's profile (its settings.ini lives next to the exe).
        if let Some(vbs) = vbs_dir() {
            let _ = fs::create_dir_all(&vbs);
            let _ = run("taskkill", &["/f", "/im", "view-bar-spotify.exe"]);
            soft("view-bar-spotify", put(&d.join("view-bar-spotify.exe"), &vbs.join("view-bar-spotify.exe")));
            if let Some(ra) = user_roaming_appdata() {
                let mods = ra.join(r"WinRust\mods");
                let _ = fs::create_dir_all(&mods);
                let _ = fs::write(mods.join("view-bar-spotify.txt"), include_str!("../../mods/view-bar-spotify.txt"));
            }
            let wa = user_local_appdata().unwrap().join(r"Microsoft\WindowsApps");
            let _ = fs::create_dir_all(&wa);
            let _ = fs::write(wa.join("viewbar.cmd"), format!("@echo off\r\nrem View Bar Spotify\r\nset \"how=\"\r\nif /i \"%~1\"==\"off\" set \"how=--close\"\r\nstart \"\" \"{}\" %how%\r\n", vbs.join("view-bar-spotify.exe").display()));
            let _ = winrust_common::launch::program(&vbs.join("view-bar-spotify.exe").to_string_lossy());
        }
        let dst = bar_dir().join("topbar.exe");
        if !kill_bar() {
            return Err(t!("старая панель не закрылась, установка остановлена: перезагрузите компьютер и попробуйте снова", "the old bar would not close, so the install stopped: restart the PC and try again", zh: "旧任务栏没能关掉，安装已停止：请重启电脑后再试", tw: "舊工作列沒能關掉，安裝已停止：請重新啟動電腦後再試").into());
        }
        put(&d.join("topbar.exe"), &dst)?;
        fs::create_dir_all(tm_dir()).map_err(|e| e.to_string())?;
        put(&d.join("rs-du.exe"), &tm_dir().join("rs-du.exe"))?; // topbar menu "Чистильщик диска"
        let rsh = bar_dir().join("reshell.exe"); // Win+1/2/3 desktop hotkeys, no args = hotkeys
        let _ = run("taskkill", &["/f", "/im", "reshell.exe"]);
        put(&d.join("reshell.exe"), &rsh)?;
        if logon_task("reshell", &rsh) {
            let _ = run("reg", &["delete", RUN_KEY, "/v", "reshell", "/f"]);
        } else {
            run("reg", &["add", RUN_KEY, "/v", "reshell", "/t", "REG_SZ", "/d", &format!("\"{}\"", rsh.display()), "/f"])?; // fallback
        }
        let _ = winrust_common::launch::program(&rsh.to_string_lossy());
        run(dst.to_str().unwrap(), &["--restore", "--no-shell"])?; // clean state, no Explorer rebound: the new bar starts next in case a killed instance left the taskbar hidden
        // The bar runs elevated (a task with the highest run level starts it at logon without a UAC prompt): that lets it close
        // elevated windows and click elevated apps' tray icons. It starts everything else through explorer, i.e. unelevated.
        // Fallback when the task cannot be made: the plain Run key and a normal-rights bar.
        // A guardian may have respawned a bar while the files were being put in place; that copy
        // can be the old binary with the old settings, so it goes too and exactly one new bar starts.
        if !winrust_common::proc::pids("topbar.exe").is_empty() && !kill_bar() {
            return Err(t!("старая панель не закрылась, установка остановлена: перезагрузите компьютер и попробуйте снова", "the old bar would not close, so the install stopped: restart the PC and try again", zh: "旧任务栏没能关掉，安装已停止：请重启电脑后再试", tw: "舊工作列沒能關掉，安裝已停止：請重新啟動電腦後再試").into());
        }
        if user_task("topbar", &dst, "", true, crate::task::When::Logon).is_ok() && crate::task::run("topbar").is_ok() {
            let _ = run("reg", &["delete", RUN_KEY, "/v", "topbar", "/f"]);
        } else {
            WARN.lock().unwrap().push(t!("задача topbar не создана: запуск через Run, без прав администратора", "topbar task was not created: it starts via Run, without administrator rights", ja: "topbar タスクを作成できませんでした: 管理者権限なしで Run 経由で起動します", pt: "a tarefa topbar não foi criada: ela inicia pelo Run, sem direitos de administrador", zh: "topbar 计划任务未创建：它将通过 Run 启动，没有管理员权限", es: "no se creó la tarea topbar: se inicia mediante Run, sin permisos de administrador", de: "Aufgabe topbar wurde nicht erstellt: Sie startet über Run, ohne Administratorrechte", fr: "la tâche topbar n’a pas été créée : elle démarre via Run, sans droits d’administrateur", tr: "topbar görevi oluşturulamadı: yönetici izni olmadan Çalıştır üzerinden başlayacak", tw: "未建立 topbar 排程工作：它將透過 Run 機碼啟動，且不具系統管理員權限", uk: "завдання topbar не створено: запуск через Run, без прав адміністратора").into());
            run("reg", &["add", RUN_KEY, "/v", "topbar", "/t", "REG_SZ", "/d", &format!("\"{}\"", dst.display()), "/f"])?;
            let _ = winrust_common::launch::program(&dst.to_string_lossy()); // normal user token, like rs-launcher
        }
        restart_overlay(); // the guardian kill_bar stopped, back on duty over the new bar
        lyrics_install(d);
        soft(t!("профиль PowerShell не записан", "PowerShell profile was not written", ja: "PowerShell プロファイルを書き込めませんでした", pt: "o perfil do PowerShell não foi gravado", zh: "PowerShell 配置文件未写入", es: "no se escribió el perfil de PowerShell", de: "Das PowerShell-Profil wurde nicht geschrieben", fr: "le profil PowerShell n’a pas été écrit", tr: "PowerShell profili yazılamadı", tw: "未寫入 PowerShell 設定檔", uk: "профіль PowerShell не записано"), profile_install()); // a shell nicety, must not fail the bar install
        Ok(())
    })
}

/// The task manager's Speed page can block the Windows Start menu and widgets (boost/shell.rs), but only while the bar stands in
/// for them: without the bar there would be no Start menu at all. Only our own value goes, not another program's debugger.
fn unblock_start() {
    for exe in ["StartMenuExperienceHost.exe", "Widgets.exe", "WidgetService.exe", "PhoneExperienceHost.exe"] {
        let key = format!(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\{exe}");
        if i18n::reg::get_text(&key, "Debugger").is_some_and(|d| d.to_lowercase().ends_with(r"\system32\systray.exe")) {
            soft(exe, run("reg", &["delete", &key, "/v", "Debugger", "/f"]));
        }
    }
}

pub(crate) fn bar_uninstall() -> Result<(), String> {
    unblock_start();
    let _ = run("reg", &["delete", RUN_KEY, "/v", "topbar", "/f"]);
    let _ = crate::task::delete("topbar");
    let _ = run("reg", &["delete", RUN_KEY, "/v", "reshell", "/f"]);
    let _ = crate::task::delete("reshell");
    // guardians stopped and the bar really gone before its files go: a respawned old copy
    // would keep its island on screen through the reinstall, beside the new one
    let bar_gone = kill_bar();
    if !bar_gone {
        WARN.lock().unwrap().push(t!("старая панель не закрылась при удалении: перезагрузите компьютер", "the old bar would not close during uninstall: restart the PC", zh: "卸载时旧任务栏没能关掉：请重启电脑", tw: "解除安裝時舊工作列沒能關掉：請重新啟動電腦").into());
    }
    let _ = run("taskkill", &["/f", "/im", "oxid-settings.exe"]);
    let _ = run("taskkill", &["/f", "/im", "rusty-lyrics.exe"]);
    if let Some(ra) = user_roaming_appdata() {
        lyrics::remove(&ra.join(r"WinRust\mods"));
    }
    let _ = run("taskkill", &["/f", "/im", "view-bar-spotify.exe"]);
    if let Some(vbs) = vbs_dir() {
        let _ = fs::remove_dir_all(&vbs);
        if let Some(ra) = user_roaming_appdata() {
            let _ = fs::remove_file(ra.join(r"WinRust\mods\view-bar-spotify.txt"));
        }
        if let Some(la) = user_local_appdata() {
            let _ = fs::remove_file(la.join(r"Microsoft\WindowsApps\viewbar.cmd"));
        }
    }
    let _ = profile_uninstall();
    // Claude Code must not keep calling an exe that is about to go. The copy runs as the user (their settings.json).
    let exe = bar_dir().join("topbar.exe");
    if exe.is_file() && winrust_common::launch::executable_args(&exe, &["--claude-hooks", "off"]) {
        std::thread::sleep(std::time::Duration::from_millis(1500)); // shortcut: not awaited, see that it ran if hooks stay behind
    }
    let exe = bar_dir().join("topbar.exe"); // a killed bar cannot restore the taskbar itself
    let r = if exe.is_file() { run(exe.to_str().unwrap(), &["--restore"]) } else { Ok(()) };
    if !rx_dir().join("rust-explorer.exe").is_file() {
        winrust_common::settings::ensure_explorer_shell(); // with rust-explorer still there, rs-shell keeps the session
    }
    if r.is_ok() {
        let _ = fs::remove_dir_all(bar_dir()); // a failed restore keeps the exe, so the uninstall can be repeated
    }
    cleaner_release(tm_dir().join("rtaskmgr-win32.exe").is_file());
    restart_overlay(); // still guards the desktop when rust-explorer stays installed
    r
}
