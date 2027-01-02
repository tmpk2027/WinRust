use super::*;
use super::super::wintools_links::{self, WT_LINKS};
use winrust_common::assoc::{WT_REPLACES, WT_TYPES};

pub(crate) fn wt_dir() -> PathBuf {
    install_base().join("wintools")
}

fn ifeo(exe: &str) -> String {
    format!(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\{exe}")
}

fn wt_redirected(key: &str) -> bool {
    reg_str(key, "Debugger").is_some_and(|d| d.to_lowercase().contains("wintools.exe"))
}

/// IFEO Debugger, as for Task Manager: the system files stay untouched. Another program's Debugger is left alone.
fn wt_redirect() -> Result<(), String> {
    let exe = format!("\"{}\"", wt_dir().join("wintools.exe").display());
    for name in WT_REPLACES {
        let key = ifeo(name);
        if reg_str(&key, "Debugger").is_some() && !wt_redirected(&key) {
            soft(name, Err(tf!("уже заменён другой программой, не трогаю", "already replaced by another program, left alone", es: "ya reemplazado por otro programa, se deja como está", tw: "已由其他程式取代，保持不變", uk: "уже замінено іншою програмою, не чіпаю")));
            continue;
        }
        // Windows 11 filters notepad.exe to its Store app, which skips the Debugger above
        if reg_dword(&key, "UseFilter") == Some(1) {
            run("reg", &["add", &key, "/v", "WinRustUseFilter", "/t", "REG_DWORD", "/d", "1", "/f"])?;
            run("reg", &["add", &key, "/v", "UseFilter", "/t", "REG_DWORD", "/d", "0", "/f"])?;
        }
        // one refused IFEO key warns and the rest still redirect, instead of failing all
        soft(name, run("reg", &["add", &key, "/v", "Debugger", "/t", "REG_SZ", "/d", &exe, "/f"]));
    }
    Ok(())
}

fn wt_restore() -> Result<(), String> {
    // One refused IFEO key must not strand the rest; the caller keeps wintools.exe while
    // any Debugger still points at it, so Notepad and the rest keep starting.
    let mut errs = Vec::new();
    for name in WT_REPLACES {
        let key = ifeo(name);
        if wt_redirected(&key) {
            if let Err(e) = run("reg", &["delete", &key, "/v", "Debugger", "/f"]) {
                errs.push(format!("{name}: {e}"));
            }
        }
        if reg_dword(&key, "WinRustUseFilter") == Some(1) {
            if let Err(e) = run("reg", &["add", &key, "/v", "UseFilter", "/t", "REG_DWORD", "/d", "1", "/f"])
                .and_then(|()| run("reg", &["delete", &key, "/v", "WinRustUseFilter", "/f"])) {
                errs.push(format!("{name}: {e}"));
            }
        }
    }
    if errs.is_empty() { Ok(()) } else { Err(errs.join("; ")) }
}

fn wt_links(remove: bool) {
    let exe = wt_dir().join("wintools.exe");
    let quote = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "''"));
    for (i, (ru, en, tool)) in WT_LINKS.into_iter().enumerate() {
        let preferred = start_lnk(i18n::tables::extra(en, t!(ru, en)));
        let names = wintools_links::names(ru, en).into_iter().map(|n| quote(&start_lnk(n))).collect::<Vec<_>>().join(",");
        let script = format!("& {{\n{}\n}} {} '{tool}' {i} {} @({names}) ${remove}",
            include_str!("../wintools-link.ps1"), quote(&exe), quote(&preferred));
        soft(en, run("powershell", &["-NoProfile", "-NonInteractive", "-Command", &script]));
    }
}


/// Per-user replacement without admin: HKCU App Paths sends bare `notepad`/`calc`/... shell launches to an
/// alias hardlink of wintools.exe (the alias name tells it which tool to open). Same result as the IFEO
/// takeover for Run box / Start / ShellExecute launches; IFEO (optional admin) also catches full-path starts.
fn wt_app_paths(remove: bool) {
    for name in WT_REPLACES {
        let key = format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths\{name}");
        let alias = wt_dir().join(name);
        if remove {
            if out("reg", &["query", &key, "/ve"]).ok().and_then(|o| i18n::reg::value(&o).map(|(_, d)| d.to_string())).is_some_and(|v| v.eq_ignore_ascii_case(&alias.display().to_string())) {
                let _ = run("reg", &["delete", &key, "/f"]);
            }
            continue;
        }
        let _ = fs::remove_file(&alias); // recreate: an update replaced wintools.exe, the old hardlink is stale
        if fs::hard_link(wt_dir().join("wintools.exe"), &alias).is_ok() {
            soft(name, run("reg", &["add", &key, "/ve", "/d", &alias.display().to_string(), "/f"]));
        }
    }
}

/// Shortcuts, then Windows' own programs are redirected to ours.
pub(crate) fn wt_install() -> Result<(), String> {
    tool_install("wintools.exe", &wt_dir(), None)?;
    wt_links(false);
    soft("Open with", wt_open_with());
    wt_app_paths(false);
    if elevated() { wt_redirect() } else {
        let _ = optional_admin("Notepad/Calc/Regedit full-path replacement (bare names already open WinRust tools)");
        Ok(())
    }
}

/// "Open with" and Default apps entries; Windows lets only the user pick the default.
fn wt_open_with() -> Result<(), String> {
    let exe = wt_dir().join("wintools.exe").display().to_string();
    let add = |key: &str, name: Option<&str>, data: &str| {
        let mut a = vec!["add", key, "/d", data, "/f"];
        match name {
            Some(n) => a.extend(["/v", n]),
            None => a.push("/ve"),
        }
        run("reg", &a)
    };
    for (prog, app, tool, what, exts) in WT_TYPES {
        let what = i18n::tables::extra(what, what);
        add(&format!(r"HKCU\Software\Classes\{prog}"), None, what)?;
        add(&format!(r"HKCU\Software\Classes\{prog}\shell\open\command"), None, &format!("\"{exe}\" {tool} \"%1\""))?;
        let caps = format!(r"Software\WinRust\wintools\{tool}\Capabilities");
        add(&format!(r"HKCU\{caps}"), Some("ApplicationName"), i18n::tables::extra(app, app))?;
        add(&format!(r"HKCU\{caps}"), Some("ApplicationDescription"), what)?;
        for e in exts {
            add(&format!(r"HKCU\{caps}\FileAssociations"), Some(&format!(".{e}")), prog)?;
            add(&format!(r"HKCU\Software\Classes\.{e}\OpenWithProgids"), Some(prog), "")?;
        }
        add(r"HKCU\Software\RegisteredApplications", Some(app), &caps)?;
    }
    Ok(())
}

fn wt_open_without() {
    for (prog, app, _, _, exts) in WT_TYPES {
        for e in exts {
            let _ = run("reg", &["delete", &format!(r"HKCU\Software\Classes\.{e}\OpenWithProgids"), "/v", prog, "/f"]);
        }
        let _ = run("reg", &["delete", r"HKCU\Software\RegisteredApplications", "/v", app, "/f"]);
        let _ = run("reg", &["delete", &format!(r"HKCU\Software\Classes\{prog}"), "/f"]);
    }
    let _ = run("reg", &["delete", r"HKCU\Software\WinRust\wintools", "/f"]);
}

pub(crate) fn wt_uninstall() -> Result<(), String> {
    let redirected = WT_REPLACES.iter().any(|n| wt_redirected(&ifeo(n)));
    if redirected && !elevated() {
        let _ = optional_admin("Notepad/WordPad replacement removal (IFEO)");
        wt_links(true);
        wt_open_without();
        wt_app_paths(true);
        // keep the exe the IFEO Debugger points at, and say the removal did not finish
        return Err(t!("记事本等接管还在（需要管理员权限才能去掉），程序文件先保留；以管理员身份运行 WinRust 再卸载", "The Notepad-style takeover is still in place (removing it needs administrator rights), so the program files were kept; run WinRust as administrator and remove again", zh: "记事本等接管还在（需要管理员权限才能去掉），程序文件先保留；以管理员身份运行 WinRust 再卸载", tw: "記事本等接管還在（需要系統管理員權限才能去掉），程式檔案先保留；以系統管理員身分執行 WinRust 再解除安裝").into());
    }
    wt_restore()?; // first: with the exe gone, Notepad and the rest would not start at all
    wt_links(true);
    wt_open_without();
    wt_app_paths(true);
    if elevated() {
        // legacy administrator Open-with entries
        for (prog, app, _, _, exts) in WT_TYPES {
            for e in exts {
                let _ = run("reg", &["delete", &format!(r"HKLM\SOFTWARE\Classes\.{e}\OpenWithProgids"), "/v", prog, "/f"]);
            }
            let _ = run("reg", &["delete", r"HKLM\SOFTWARE\RegisteredApplications", "/v", app, "/f"]);
            let _ = run("reg", &["delete", &format!(r"HKLM\SOFTWARE\Classes\{prog}"), "/f"]);
        }
        let _ = run("reg", &["delete", r"HKLM\SOFTWARE\WinRust\wintools", "/f"]);
    }
    tool_remove("wintools.exe", &wt_dir(), None);
    Ok(())
}
