//! Real-folder desktop boxes and tab merging (DeskBox-inspired, own code): a box
//! maps an existing folder in place — files are never moved or locked by mapping,
//! the box lists that folder live and double-click opens the real item. Several
//! group/folder boxes can merge into one box with tabs. Config lives in
//! `desktop-groups.txt` (`folder` / `merge` / `tab` lines, see groups.rs).

use super::*;
use super::groups::{FolderDef, GroupDef, GroupsCfg};
use std::collections::HashMap;

/// One mergeable box member: a smart group or a mapped folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Member { Group(usize), Folder(usize) }

pub(crate) fn folder_key(path: &str) -> String { format!("folder:{path}") }

pub(crate) fn member_key(cfg: &GroupsCfg, defs: &[GroupDef], m: Member) -> String {
    match m {
        Member::Group(i) => defs[i].name.clone(),
        Member::Folder(i) => folder_key(&cfg.folders[i].path),
    }
}

pub(crate) fn member_name(cfg: &GroupsCfg, defs: &[GroupDef], m: Member) -> String {
    match m {
        Member::Group(i) => defs[i].name.clone(),
        Member::Folder(i) => cfg.folders[i].name.clone(),
    }
}

/// Every member in display order: groups first (custom, then built-in), then folders.
pub(crate) fn members(cfg: &GroupsCfg, defs: &[GroupDef]) -> Vec<Member> {
    (0..defs.len()).map(Member::Group).chain((0..cfg.folders.len()).map(Member::Folder)).collect()
}

fn resolve(cfg: &GroupsCfg, defs: &[GroupDef], key: &str) -> Option<Member> {
    if let Some(p) = key.strip_prefix("folder:") {
        if let Some(i) = cfg.folders.iter().position(|f| f.path.eq_ignore_ascii_case(p)) { return Some(Member::Folder(i)); }
    }
    defs.iter().position(|d| d.name == key).map(Member::Group)
}

/// Display units: merged members share one unit (at the first member's place),
/// everything else is its own unit. Stale/duplicate merge keys are dropped. Pure.
pub(crate) fn units(cfg: &GroupsCfg, defs: &[GroupDef]) -> Vec<Vec<Member>> {
    let all = members(cfg, defs);
    let mut claimed: Vec<Member> = Vec::new();
    let mut merged: Vec<Vec<Member>> = Vec::new();
    for keys in &cfg.merges {
        let mut unit: Vec<Member> = Vec::new();
        for k in keys {
            if let Some(m) = resolve(cfg, defs, k) {
                if !claimed.contains(&m) && !unit.contains(&m) { unit.push(m); }
            }
        }
        if unit.len() >= 2 {
            claimed.extend(unit.iter().copied());
            merged.push(unit);
        }
    }
    let mut out: Vec<Vec<Member>> = Vec::new();
    for m in all {
        if let Some(u) = merged.iter().find(|u| u.contains(&m)) {
            if u[0] == m { out.push(u.clone()); }
        } else {
            out.push(vec![m]);
        }
    }
    out
}

/// The unit's key: its first member's key (position/active-tab storage). Pure.
pub(crate) fn unit_key(cfg: &GroupsCfg, defs: &[GroupDef], unit: &[Member]) -> String {
    unit.first().map(|&m| member_key(cfg, defs, m)).unwrap_or_default()
}

/// Which member of a unit is shown: the saved active tab, else the first. Pure.
pub(crate) fn active_member(cfg: &GroupsCfg, defs: &[GroupDef], unit: &[Member]) -> Member {
    let want = cfg.active_tab.get(&unit_key(cfg, defs, unit));
    unit.iter().copied().find(|&m| want.is_some_and(|w| w == &member_key(cfg, defs, m))).unwrap_or(unit[0])
}

/// Merge two members into one tabbed box: joins an existing merge when either
/// side already has one, unions both merges when both do. Pure over the cfg.
pub(crate) fn merge_members(cfg: &mut GroupsCfg, defs: &[GroupDef], a: Member, b: Member) {
    if a == b { return; }
    let (ka, kb) = (member_key(cfg, defs, a), member_key(cfg, defs, b));
    let mut rest: Vec<Vec<String>> = Vec::new();
    let mut unit: Vec<String> = vec![ka.clone(), kb.clone()];
    for keys in cfg.merges.drain(..) {
        if keys.contains(&ka) || keys.contains(&kb) {
            for k in keys { if !unit.contains(&k) { unit.push(k); } }
        } else {
            rest.push(keys);
        }
    }
    // keep display order inside the unit so tab order is stable
    let order: Vec<String> = members(cfg, defs).iter().map(|&m| member_key(cfg, defs, m)).collect();
    unit.sort_by_key(|k| order.iter().position(|o| o == k).unwrap_or(usize::MAX));
    rest.push(unit);
    cfg.merges = rest;
}

/// Split the merge that contains `key` back into single boxes. Pure over the cfg.
pub(crate) fn unmerge(cfg: &mut GroupsCfg, key: &str) {
    cfg.merges.retain(|keys| !keys.iter().any(|k| k == key));
    cfg.active_tab.remove(key);
}

/// One listed item of a mapped folder (the real file, opened in place).
#[derive(Clone, Debug)]
pub(crate) struct Entry { pub name: String, pub path: PathBuf, pub is_dir: bool }

/// At most this many items are listed for a box; the painted window scrolls
/// over them (desk/boxctl.rs) and the title shows the real total.
pub(crate) const SHOWN_CAP: usize = 1000;

/// List a mapped folder: folders first, then by name; hidden/system items and
/// desktop.ini stay out, like the desktop itself. Returns (shown, total).
/// A missing/unreadable folder yields (empty, 0) — the box stays as a drop
/// target and says so instead of vanishing.
pub(crate) fn entries(path: &Path) -> (Vec<Entry>, usize) {
    // cached by the folder's mtime: layout runs on every box-drag cell change
    thread_local! { static CACHE: std::cell::RefCell<HashMap<PathBuf, (Option<std::time::SystemTime>, Vec<Entry>, usize)>> = std::cell::RefCell::new(HashMap::new()); }
    let sig = signature(path);
    if let Some(hit) = CACHE.with_borrow(|c| c.get(path).filter(|(s, ..)| *s == sig).map(|(_, e, t)| (e.clone(), *t))) { return hit; }
    let (shown, total) = entries_uncached(path);
    CACHE.with_borrow_mut(|c| { if c.len() > 32 { c.clear(); } c.insert(path.to_path_buf(), (sig, shown.clone(), total)); });
    (shown, total)
}

fn entries_uncached(path: &Path) -> (Vec<Entry>, usize) {
    let Ok(rd) = fs::read_dir(path) else { return (Vec::new(), 0) };
    let mut all: Vec<Entry> = Vec::new();
    for e in rd.filter_map(Result::ok) {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.eq_ignore_ascii_case("desktop.ini") { continue; }
        let Ok(md) = e.metadata() else { continue };
        if md.file_attributes() & 0x2 != 0 || md.file_attributes() & 0x4 != 0 { continue; } // hidden / system
        all.push(Entry { name, path: e.path(), is_dir: md.is_dir() });
    }
    all.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    let total = all.len();
    all.truncate(SHOWN_CAP);
    (all, total)
}

/// Cheap change signature of a mapped folder (its own mtime moves on
/// add/remove/rename inside it). Pure given the metadata result.
fn signature(path: &Path) -> Option<std::time::SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The 2 s desktop timer calls this: when a mapped folder changed on disk,
/// relayout so the box follows the real folder. Throttled, stat-only.
pub(crate) fn tick(list: HWND) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    thread_local! { static SEEN: std::cell::RefCell<HashMap<String, Option<std::time::SystemTime>>> = std::cell::RefCell::new(HashMap::new()); }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if now.saturating_sub(LAST.load(Ordering::Relaxed)) < 4 { return; }
    LAST.store(now, Ordering::Relaxed);
    let cfg = groups::load_cfg();
    if !cfg.enabled || cfg.boxes_hidden || cfg.folders.is_empty() { return; }
    let changed = SEEN.with_borrow_mut(|seen| {
        let mut any = seen.len() != cfg.folders.len();
        for f in &cfg.folders {
            let sig = signature(Path::new(&f.path));
            if seen.insert(f.path.clone(), sig) != Some(sig) { any = true; }
        }
        seen.retain(|p, _| cfg.folders.iter().any(|f| &f.path == p));
        any
    });
    if changed {
        desk::relayout(list);
        unsafe { desk_alpha::request_render(list) };
    }
}

/// Open a real item from a box: folders in our own file manager, files with
/// their default program. Failure is said out loud, never silent.
pub(crate) fn open_path(h: HWND, path: &Path) {
    if !path.exists() {
        let names = path.display().to_string();
        return warn(h, &tf!("Не удалось найти: {names}. Возможно, переместили или удалили.", "Couldn't find: {names}. It may have been moved or deleted.", zh: "找不到：{names}。可能已被移动或删除。", tw: "找不到：{names}。可能已被移動或刪除。"));
    }
    if path.is_dir() {
        // Never fall back to the native Explorer window popping up: say it failed instead.
        if std::env::current_exe().map_or(true, |e| std::process::Command::new(e).arg(path).spawn().is_err()) {
            let names = path.display().to_string();
            warn(h, &tf!("Не удалось открыть: {names}", "Couldn't open: {names}", zh: "打不开：{names}", tw: "打不開：{names}"));
        }
        return;
    }
    let (hw, p) = (h as usize, path.to_path_buf());
    std::thread::spawn(move || unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let dir = p.parent().map(|d| w(&d.to_string_lossy()));
        let dir_ptr = dir.as_ref().map_or(ptr::null(), |d| d.as_ptr());
        let r = ShellExecuteW(hw as HWND, w("open").as_ptr(), w(&p.to_string_lossy()).as_ptr(), ptr::null(), dir_ptr, SW_SHOWNORMAL) as usize;
        if r <= 32 {
            let names = p.display().to_string();
            warn(hw as HWND, &tf!("Не удалось открыть: {names}", "Couldn't open: {names}", zh: "打不开：{names}", tw: "打不開：{names}"));
        }
    });
}

fn clean_name(s: &str) -> String {
    let s: String = s.chars().map(|c| if "|\t\r\n".contains(c) { ' ' } else { c }).collect();
    let s = s.trim().to_string();
    if s.is_empty() { "Folder".into() } else { s }
}

/// Menu: pick an existing folder and pin it as a desktop box. Mapping never
/// moves or locks the folder; removing the box later deletes nothing.
pub(crate) fn add_folder_box(h: HWND) {
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    let picked = unsafe {
        let Ok(dialog) = windows::Win32::System::Com::CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, windows::Win32::System::Com::CLSCTX_INPROC_SERVER) else {
            return warn(h, t!("Не удалось открыть выбор папки.", "Couldn't open the folder picker.", zh: "打不开文件夹选择框。", tw: "打不開資料夾選擇框。"));
        };
        let _ = dialog.SetOptions(windows::Win32::UI::Shell::FOS_PICKFOLDERS | windows::Win32::UI::Shell::FOS_FORCEFILESYSTEM);
        let title = windows::core::HSTRING::from(t!("Выберите папку для коробки на рабочем столе", "Pick a folder for the desktop box", zh: "选择要钉成桌面盒子的文件夹", tw: "選擇要釘成桌面盒子的資料夾"));
        let _ = dialog.SetTitle(&title);
        if dialog.Show(Some(windows::Win32::Foundation::HWND(h))).is_err() { return; } // cancelled: nothing to say
        dialog.GetResult().and_then(|r| r.GetDisplayName(SIGDN_FILESYSPATH)).ok().map(|s| {
            let text = s.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(s.0 as *const std::ffi::c_void));
            PathBuf::from(text)
        })
    };
    let Some(path) = picked.filter(|p| p.is_dir()) else { return };
    if sh::desktop_dirs().iter().any(|d| d.to_string_lossy().trim_end_matches('\\').eq_ignore_ascii_case(path.to_string_lossy().trim_end_matches('\\'))) {
        return warn(h, t!("Рабочий стол уже показан значками; выберите другую папку.", "The desktop itself is already shown as icons; pick another folder.", zh: "桌面本身已经是图标了，请选其他文件夹。", tw: "桌面本身已經是圖示了，請選其他資料夾。"));
    }
    let mut cfg = groups::load_cfg();
    let path_s = path.to_string_lossy().into_owned();
    if cfg.folders.iter().any(|f| f.path.eq_ignore_ascii_case(&path_s)) {
        return warn(h, t!("Эта папка уже закреплена коробкой.", "That folder is already pinned as a box.", zh: "这个文件夹已经钉成盒子了。", tw: "這個資料夾已經釘成盒子了。"));
    }
    let name = clean_name(&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path_s.clone()));
    cfg.folders.push(FolderDef { name, path: path_s });
    cfg.enabled = true; // folder boxes live in the smart-grouping layout
    groups::save_cfg(&cfg);
    desk::relayout(ST.with_borrow(|st| st.list));
}

/// Menu: remove a folder box mapping. The real folder and its files stay put.
pub(crate) fn remove_folder_box(index: usize) {
    let mut cfg = groups::load_cfg();
    if index >= cfg.folders.len() { return; }
    let gone = cfg.folders.remove(index);
    let key = folder_key(&gone.path);
    for keys in &mut cfg.merges { keys.retain(|k| k != &key); }
    cfg.merges.retain(|keys| keys.len() >= 2);
    cfg.pos.remove(&key);
    cfg.sizes.remove(&key);
    cfg.active_tab.remove(&key);
    cfg.active_tab.retain(|_, v| v != &key);
    cfg.collapsed.retain(|c| c != &key);
    groups::save_cfg(&cfg);
    desk::relayout(ST.with_borrow(|st| st.list));
}


/// Where an external drop on a box lands: the mapped folder, or the desktop
/// itself for a group box. None = not on a box.
pub(crate) fn box_drop_dest(list_pt: (i32, i32)) -> Option<PathBuf> {
    match desk::box_drop_at(list_pt) {
        Some((Some(folder), _)) if folder.is_dir() => Some(folder),
        Some((_, Some(_))) => Some(cur_dir()),
        _ => None,
    }
}

/// External files dropped into a group box (screen point) join that group.
pub(crate) fn assign_dropped_group(screen_pt: (i32, i32), paths: &[PathBuf]) {
    let mut p = POINT { x: screen_pt.0, y: screen_pt.1 };
    let list = ST.with_borrow(|st| st.list);
    unsafe { ScreenToClient(list, &mut p) };
    if let Some((None, Some(group))) = desk::box_drop_at((p.x, p.y)) {
        let mut cfg = groups::load_cfg();
        for path in paths {
            if let Some(n) = path.file_name() { let n = n.to_string_lossy().to_lowercase(); cfg.loose.remove(&n); cfg.manual.insert(n, group.clone()); }
        }
        groups::save_cfg(&cfg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg_with() -> (GroupsCfg, Vec<GroupDef>) {
        let mut cfg = GroupsCfg::default();
        cfg.folders.push(FolderDef { name: "Work".into(), path: "D:\\Work".into() });
        cfg.folders.push(FolderDef { name: "Pics".into(), path: "D:\\Pics".into() });
        let defs = groups::all_defs(&cfg);
        (cfg, defs)
    }

    #[test]
    fn units_merge_and_drop_stale_keys() {
        let (mut cfg, defs) = cfg_with();
        cfg.merges.push(vec![defs[2].name.clone(), folder_key("D:\\Work"), "no-such-group".into()]);
        cfg.merges.push(vec![folder_key("D:\\Work"), folder_key("D:\\Pics")]); // Work already claimed
        let us = units(&cfg, &defs);
        assert!(us.iter().any(|u| u == &vec![Member::Group(2), Member::Folder(0)]));
        assert!(us.iter().any(|u| u == &vec![Member::Folder(1)]));
        assert_eq!(us.len(), defs.len() + 1);
    }

    #[test]
    fn merge_unions_and_unmerge_splits() {
        let (mut cfg, defs) = cfg_with();
        merge_members(&mut cfg, &defs, Member::Group(0), Member::Folder(0));
        merge_members(&mut cfg, &defs, Member::Folder(0), Member::Folder(1));
        assert_eq!(cfg.merges.len(), 1);
        assert_eq!(cfg.merges[0].len(), 3);
        let unit = units(&cfg, &defs).into_iter().find(|u| u.len() == 3).unwrap();
        cfg.active_tab.insert(unit_key(&cfg, &defs, &unit), folder_key("D:\\Pics"));
        assert_eq!(active_member(&cfg, &defs, &unit), Member::Folder(1));
        let first = cfg.merges[0][0].clone();
        unmerge(&mut cfg, &first);
        assert!(cfg.merges.is_empty());
    }

    #[test]
    fn entries_sort_folders_first_and_cap() {
        let dir = std::env::temp_dir().join(format!("rx-folderbox-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("b.txt"), b"x").unwrap();
        fs::write(dir.join("a.txt"), b"x").unwrap();
        fs::write(dir.join("desktop.ini"), b"x").unwrap();
        let (shown, total) = entries(&dir);
        assert_eq!(total, 3);
        assert_eq!(shown[0].name, "sub");
        assert_eq!(shown[1].name, "a.txt");
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(entries(Path::new("Z:\\no-such-folder-xyz")).1, 0);
    }
}
