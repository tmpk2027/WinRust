use crate::*;

pub(crate) const MOD_KEY0: i32 = 100;

pub(crate) static LAST_HOTKEY_SIG: std::sync::Mutex<Option<([u32; 3], bool)>> = std::sync::Mutex::new(None);

/// Combinations already reported as taken in this run: a failed registration is retried on the
/// 30 s timer (Explorer may let go, the bar may come up), but the user is told only once.
static WARNED_TAKEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// A plain Win+key chord belongs to the Windows shell (Win+R, Win+S, ...): Explorer holds it, so
/// `RegisterHotKey` failing for one is expected, not another program stealing our shortcut. The
/// bar's keyboard hook serves those chords while it runs; without the bar Explorer serves Win+R
/// itself. Warning about them only scares the user at every logon when the launcher starts first.
pub(crate) fn shell_owned(mods: u32) -> bool {
    mods == winrust_common::shortcuts::MOD_WIN
}

/// The taken combinations worth a warning: not shell-owned, and not already reported.
pub(crate) fn warnable(taken: Vec<String>, shell: &[String], warned: &mut Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for k in taken {
        if !shell.contains(&k) && !warned.contains(&k) {
            warned.push(k.clone());
            out.push(k);
        }
    }
    out
}

pub(crate) fn launcher_hotkey_sig(table: &winrust_common::shortcuts::Table, bar: bool) -> ([u32; 3], bool) {
    use winrust_common::shortcuts::Action;
    ([table[Action::SearchOpen as usize].pack(), table[Action::SearchRun as usize].pack(), table[Action::SearchWinS as usize].pack()], bar)
}

/// (Re)registers the configurable hotkeys (winrust_common::shortcuts): 1 search, 2 Run, 4 search again. Win+key ones are
/// left to topbar's keyboard hook while it runs (it posts the same WM_HOTKEY).
/// Returns `None` when the relevant shortcuts and topbar state are unchanged (unless `force`), else
/// `Some((search_open_ok, taken))`: every key another program already holds, so the caller can say so
/// instead of the shortcut silently doing nothing.
pub(crate) unsafe fn sync_hotkeys(h: HWND, force: bool) -> Option<(bool, Vec<String>)> {
    use winrust_common::shortcuts::{self as sc, Action};
    let bar = !FindWindowW(wide("topbar").as_ptr(), null()).is_null();
    let table = sc::snapshot();
    let sig = launcher_hotkey_sig(&table, bar);
    {
        let last = LAST_HOTKEY_SIG.lock().unwrap();
        if !force && *last == Some(sig) {
            return None;
        }
    }
    let (mut ok, mut taken, mut shell) = (true, Vec::new(), Vec::new());
    for (id, a) in [(1, Action::SearchOpen), (2, Action::SearchRun), (4, Action::SearchWinS)] {
        UnregisterHotKey(h, id);
        let s = table[a as usize];
        if s.is_none() || (id != 1 && bar && s.mods & sc::MOD_WIN != 0) {
            continue;
        }
        if RegisterHotKey(h, id, s.mods | MOD_NOREPEAT, s.vk) == 0 {
            ok &= id != 1;
            if shell_owned(s.mods) {
                shell.push(s.display());
            }
            taken.push(s.display());
        }
    }
    // Only a fully registered set is remembered: a failed one stays pending and the 30 s timer
    // retries it (the bar may still be starting, Explorer may let go of a Win+key chord).
    if taken.is_empty() {
        *LAST_HOTKEY_SIG.lock().unwrap() = Some(sig);
    }
    let taken = warnable(taken, &shell, &mut WARNED_TAKEN.lock().unwrap());
    Some((ok, taken))
}

/// Says which search shortcuts another program already holds (they can be changed in the shortcuts
/// settings, `common::shortcuts`); never leaves a dead key unexplained.
pub(crate) fn warn_taken(taken: Vec<String>) {
    if taken.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let key = taken.join(", ");
        let text = winrust_common::tf!("Горячая клавиша {} занята другой программой", "Shortcut {} is already in use by another program", ja: "ショートカット {} は他のプログラムで使用中です", pt: "O atalho {} já está em uso por outro programa", zh: "快捷键 {} 已被其他程序占用", es: "El atajo {} ya lo usa otro programa", tw: "快速鍵 {} 已被其他程式使用", uk: "Гаряча клавіша {} зайнята іншою програмою", fr: "Le raccourci {} est déjà utilisé par un autre programme", de: "Das Tastenkürzel {} wird bereits von einem anderen Programm verwendet", tr: "{} kısayolu başka bir program tarafından kullanılıyor", key);
        unsafe { MessageBoxW(null_mut(), wide(&text).as_ptr(), wide(launcher_title()).as_ptr(), MB_ICONERROR) };
    });
}

pub(crate) unsafe fn reload_hotkeys(h: HWND) {
    winrust_common::shortcuts::reload();
    if let Some((_, taken)) = sync_hotkeys(h, false) {
        warn_taken(taken);
        InvalidateRect(h, null(), 0);
    }
}
pub(crate) unsafe fn load_mods(h: HWND) {
    use winrust_common::mods::Mod;
    // an elevated card would run a user-writable file as admin: mods only with normal rights
    if winrust_common::proc::elevated() {
        return;
    }
    let mut mods = winrust_common::mods::load();
    load_scripts();
    // a script's hotkeys and commands join the list as "rhai:<script>:<h|c><n>" commands
    let scripts = st(|s| s.scripts.iter().map(|x| x.2.clone()).collect::<Vec<_>>());
    for (si, sc) in scripts.iter().enumerate() {
        let Some(sc) = sc else { continue };
        for (i, (combo, _)) in sc.hotkeys.iter().enumerate() {
            if let Some((m, vk)) = winrust_common::mods::combo(combo) {
                mods.push(Mod::Hotkey { mods: m, vk, cmd: format!("{}{si}:h{i}", quick::SCRIPT) });
            }
        }
        for (i, (name, _)) in sc.commands.iter().enumerate() {
            mods.push(Mod::Command { name: name.clone(), cmd: format!("{}{si}:c{i}", quick::SCRIPT) });
        }
    }
    let old = st(|s| s.mod_keys.len());
    for i in 0..old {
        UnregisterHotKey(h, MOD_KEY0 + i as i32);
    }
    let mut keys = vec![];
    for m in &mods {
        if let Mod::Hotkey { mods, vk, cmd } = m {
            if RegisterHotKey(h, MOD_KEY0 + keys.len() as i32, mods | MOD_NOREPEAT, *vk) != 0 {
                keys.push(cmd.clone());
            } // taken by another program: skipped
        }
    }
    st(|s| (s.mods, s.mod_keys) = (mods, keys));
    mods_rt::reset(h);
}

/// The script mods, loaded again only when a file is new or changed (loading runs the script's top level). A script that
/// fails to load says why once, and stays out until it is edited.
pub(crate) unsafe fn load_scripts() {
    let Some(d) = winrust_common::mods::dir() else { return };
    let mut files: Vec<(std::path::PathBuf, std::time::SystemTime)> = fs::read_dir(&d).into_iter().flatten().flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("rhai")))
        .filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?)))
        .collect();
    files.sort();
    let old = st(|s| std::mem::take(&mut s.scripts));
    let mut out = vec![];
    for (p, t) in files {
        if let Some(keep) = old.iter().find(|o| o.0 == p && o.1 == t) {
            out.push(keep.clone());
            continue;
        }
        let ctx = script::Ctx { name: p.file_stem().unwrap_or_default().to_string_lossy().into_owned(), dir: d.clone() };
        let loaded = fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|src| script::load(&src, std::sync::Arc::new(script_host::WinHost), ctx));
        match loaded {
            Ok(sc) => out.push((p, t, Some(std::sync::Arc::new(sc)))),
            Err(e) => {
                note(&winrust_common::tf!("Мод {} не загружен:\n{e}", "The mod {} did not load:\n{e}", ja: "MOD {} を読み込めませんでした:\n{e}", pt: "O mod {} não carregou:\n{e}", zh: "模组 {} 加载失败：\n{e}", es: "El mod {} no se cargó:\n{e}", de: "Der Mod {} wurde nicht geladen:\n{e}", fr: "Le mod {} ne s’est pas chargé :\n{e}", tr: "{} modu yüklenemedi:\n{e}", tw: "模組 {} 載入失敗：\n{e}", uk: "Мод {} не завантажено:\n{e}", p.display()), MB_ICONERROR);
                out.push((p, t, None));
            }
        }
    }
    st(|s| s.scripts = out);
}


#[cfg(test)]
mod tests {
    use super::{shell_owned, warnable};
    use winrust_common::shortcuts::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};

    #[test]
    fn plain_win_chords_are_shell_owned() {
        assert!(shell_owned(MOD_WIN), "Win+R / Win+S are Explorer's");
        assert!(!shell_owned(MOD_WIN | MOD_SHIFT), "Win+Shift+S can be registered");
        assert!(!shell_owned(MOD_CONTROL | MOD_ALT));
        assert!(!shell_owned(0));
    }

    #[test]
    fn shell_chords_and_repeats_are_not_warned_about() {
        let mut warned = Vec::new();
        let shell = vec!["Win+R".to_string(), "Win+S".to_string()];
        let taken = vec!["Win+R".to_string(), "Win+S".to_string(), "Ctrl+Alt+R".to_string()];
        assert_eq!(warnable(taken, &shell, &mut warned), ["Ctrl+Alt+R"]);
        // the 30 s retry fails again: no second warning for the same combination
        assert!(warnable(vec!["Ctrl+Alt+R".to_string()], &shell, &mut warned).is_empty());
        // a different taken combination still gets its one warning
        assert_eq!(warnable(vec!["Ctrl+Alt+Q".to_string()], &shell, &mut warned), ["Ctrl+Alt+Q"]);
    }
}
