//! DNR actions: F keys, marking, swap/equal, drives, compare, mask select, command line, quick view.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use super::cmd::{compare, help, mask_select};
use winrust_common::shortcuts::{ALL, MOD_ALT, MOD_CONTROL, MOD_SHIFT, Tool};

const VK_TAB: u32 = 0x09;
fn user_took(vk: u32, mods: u32) -> bool {
    // a shortcut the user remapped onto this key wins over the DNR meaning
    let table = winrust_common::shortcuts::snapshot();
    ALL.iter().any(|&a| a.tool() == Tool::Explorer && table[a as usize].matches(mods, vk) && a.default() != table[a as usize])
}
fn active_paths(right: bool) -> Vec<PathBuf> { if right { right_paths() } else { selected().2 } }
fn active_dir(right: bool) -> PathBuf { if right { right_dir() } else { cur_dir() } }
fn other_dir(right: bool) -> PathBuf { if right { cur_dir() } else { right_dir() } }
fn cursor_or_selected(right: bool) -> Option<PathBuf> {
    if right { cursor_path() } else { selected().2.into_iter().next() }
}

pub(crate) fn move_cursor(by: i32) {
    D.with_borrow_mut(|d| {
        let n = d.rows.len();
        if n > 0 { d.cursor = (d.cursor as i32 + by).clamp(0, n as i32 - 1) as usize; }
    });
    repaint();
}
pub(crate) unsafe fn open_cursor(h: HWND) {
    let Some((name, dir)) = D.with_borrow(|d| d.rows.get(d.cursor).map(|r| (r.name.clone(), r.dir))) else { return };
    if name == ".." {
        if let Some(p) = right_dir().parent().map(Path::to_path_buf) { set_right(p); }
    } else if dir {
        set_right(right_dir().join(name));
    } else {
        activate(h, right_dir().join(name), false);
    }
}

/// Right panel context menu: the same shell menu the left panel shows, for the cursor/marked files.
pub(crate) unsafe fn right_menu(h: HWND) {
    let paths = right_paths();
    if paths.is_empty() { return; }
    item_menu_with(h, &right_dir(), &paths, None, Some(rename_right));
    refresh();
}

fn transfer_prompt(h: HWND, right: bool, cut: bool) {
    let paths = active_paths(right);
    if paths.is_empty() { return; }
    let dest0 = other_dir(right);
    if this_pc(&dest0) || zipx::split_zip(&dest0).is_some() {
        return warn(h, t!("Другая панель не папка", "The other panel is not a folder", zh: "对面栏不是普通文件夹，先在对面打开一个文件夹", tw: "對面欄不是一般資料夾，先在對面開啟一個資料夾"));
    }
    let title = if cut {
        tf!("Перенести {} элемент(ов) в:", "Move {} item(s) to:", zh: "移动 {} 项到：", tw: "移動 {} 個項目到：", paths.len())
    } else {
        tf!("Копировать {} элемент(ов) в:", "Copy {} item(s) to:", zh: "复制 {} 项到：", tw: "複製 {} 個項目到：", paths.len())
    };
    let Some(dest) = ask(h, &title, &dest0.display().to_string()) else { return };
    let dest = PathBuf::from(dest.trim());
    if !dest.is_dir() {
        let q = tf!("Папки «{}» нет. Создать её?", "Folder \"{}\" does not exist. Create it?", zh: "文件夹「{}」不存在，要创建吗？", tw: "資料夾「{}」不存在，要建立嗎？", dest.display());
        if unsafe { MessageBoxW(h, w(&q).as_ptr(), w("WinRust Explorer").as_ptr(), MB_YESNO | MB_ICONQUESTION) } != IDYES { return; }
        if let Err(e) = fs::create_dir_all(&dest) { return warn(h, &e.to_string()); }
    }
    if paths.iter().any(|p| dest.starts_with(p) && p.is_dir()) {
        return warn(h, t!("Нельзя копировать папку в неё саму", "Cannot copy a folder into itself", zh: "不能把文件夹复制到它自己里面", tw: "不能把資料夾複製到它自己裡面"));
    }
    transfer(h, paths, dest, cut);
    if right { D.with_borrow_mut(|d| d.marked.clear()); }
    after_job(h);
    refresh();
}

fn mkdir_prompt(h: HWND, right: bool) {
    let dir = active_dir(right);
    if this_pc(&dir) || zipx::split_zip(&dir).is_some() { return; }
    let Some(name) = ask(h, t!("Новая папка", "New folder", zh: "新建文件夹", tw: "新增資料夾"), new_folder_label()) else { return };
    let name = name.trim();
    if name.is_empty() || name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
        return warn(h, bad_name_text());
    }
    match make_named_folder(&dir, name) {
        Ok(_) => {
            if right {
                refresh();
                D.with_borrow_mut(|d| if let Some(i) = d.rows.iter().position(|r| r.name == name) { d.cursor = i; });
                repaint();
            } else {
                let name = name.to_string();
                reload_then(h, move || select_row(&name));
            }
        }
        Err(e) => warn(h, &e),
    }
}

pub(crate) fn rename_right(h: HWND) {
    let Some(path) = cursor_path() else { return };
    let old = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let Some(name) = ask(h, t!("Переименовать", "Rename", zh: "重命名", tw: "重新命名"), &old) else { return };
    let name = name.trim();
    if name.is_empty() || name == old { return; }
    if name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) { return warn(h, bad_name_text()); }
    let dest = right_dir().join(name);
    if dest.exists() { return warn(h, t!("Такое имя уже есть", "That name already exists", zh: "这个名字已经有了", tw: "這個名稱已經有了")); }
    match fs::rename(&path, &dest) {
        Ok(()) => { record_rename(&path, Some(name)); refresh(); }
        Err(e) => warn(h, &e.to_string()),
    }
}

fn drive_menu(h: HWND, right: bool) {
    let drives = ui::drive_inventory();
    if drives.is_empty() { return; }
    let id = unsafe {
        let m = CreatePopupMenu();
        for (i, d) in drives.iter().enumerate() { menu::item(m, i + 1, "\u{E7F4}", &d.title, false); }
        menu::track(h, m)
    };
    if id > 0 {
        let root = PathBuf::from(&drives[id as usize - 1].root);
        if right { set_right(root); focus_right(); } else { go(h, root); focus_left(); }
    }
}

fn swap(h: HWND) {
    let (left, right) = (cur_dir(), right_dir());
    if this_pc(&right) { return; }
    set_right(left);
    go(h, right);
}
fn equal(h: HWND, right: bool) {
    if right { go(h, right_dir()); } else { set_right(cur_dir()); }
}

/// One DNR key. `right` = the key came from the right panel. True when consumed.
pub(crate) unsafe fn key(h: HWND, vk: u32, mods: u32, right: bool) -> bool {
    if desk() { return false; }
    if mods == MOD_CONTROL && vk == 0x4F && !user_took(vk, mods) { toggle(h); return true; } // Ctrl+O
    if !on() { return false; }
    if user_took(vk, mods) { return false; }
    let (ctrl, alt, shift) = (mods & MOD_CONTROL != 0, mods & MOD_ALT != 0, mods & MOD_SHIFT != 0);
    match (vk, mods) {
        (VK_TAB, 0) | (VK_TAB, MOD_SHIFT) => { if right { focus_left(); } else { focus_right(); } }
        (0x70, 0) => help(h),                                            // F1
        (0x71, 0) => if right { rename_right(h); } else { batch_rename::start(h); } // F2
        (0x72, 0) => if let Some(p) = cursor_or_selected(right) { view_file(h, &p); } // F3
        (0x73, 0) => if let Some(p) = cursor_or_selected(right).filter(|p| p.is_file()) { run_verb(h, &p, "edit"); } // F4
        (0x74, 0) => transfer_prompt(h, right, false),                   // F5
        (0x75, 0) => transfer_prompt(h, right, true),                    // F6
        (0x76, 0) => mkdir_prompt(h, right),                             // F7
        (0x77, 0) => {                                                   // F8
            let paths = active_paths(right);
            if !paths.is_empty() { delete_in_background(h, &paths); if right { D.with_borrow_mut(|d| d.marked.clear()); } }
        }
        (0x78, 0) => if right { right_menu(h); } else { bg_menu(h, None); } // F9
        (0x79, 0) => { PostMessageW(h, WM_CLOSE, 0, 0); }                // F10
        (0x70, MOD_ALT) => drive_menu(h, false),
        (0x71, MOD_ALT) => drive_menu(h, true),
        (0x74, MOD_ALT) => {                                             // Alt+F5 pack to other panel
            let paths = active_paths(right);
            if !paths.is_empty() {
                let base = if paths.len() == 1 { paths[0].file_stem().unwrap_or_default().to_string_lossy().into_owned() } else { "Archive".into() };
                let dest = jobs::free_name(&other_dir(right), &format!("{base}.zip"), false);
                jobs::zip(h as isize, paths, dest);
                after_job(h);
            }
        }
        (0x71, MOD_SHIFT) => {                                           // Shift+F2 unpack to other panel
            let paths: Vec<(PathBuf, PathBuf)> = active_paths(right).into_iter().map(|p| (p, other_dir(right))).collect();
            if !paths.is_empty() { jobs::extract(h as isize, paths); after_job(h); }
        }
        (0x76, MOD_ALT) => search_focus(),                               // Alt+F7
        (0x55, MOD_CONTROL) => swap(h),                                  // Ctrl+U
        (0xBB, MOD_CONTROL) => equal(h, right),                          // Ctrl+=
        (0x51, MOD_CONTROL) => {                                         // Ctrl+Q
            D.with_borrow_mut(|d| { d.quick = !d.quick; d.seen_sel.clear(); });
            save(); repaint();
        }
        (0x52, MOD_CONTROL) => { reload_kept(h); refresh(); }            // Ctrl+R
        (0x0D, MOD_CONTROL) => {                                         // Ctrl+Enter: name to command line
            if let Some(p) = cursor_or_selected(right) {
                let cmd = D.with_borrow(|d| d.cmd);
                let name = format!("\"{}\" ", p.file_name().unwrap_or_default().to_string_lossy());
                let len = GetWindowTextLengthW(cmd);
                SendMessageW(cmd, EM_SETSEL, len as usize, len as isize);
                SendMessageW(cmd, EM_REPLACESEL, 1, w(&name).as_ptr() as isize);
                SetFocus(cmd);
            }
        }
        (0x4A, MOD_ALT) => { let dir = active_dir(right); if dir.is_dir() { open_term(h, &dir); } } // Alt+J
        (0x43, MOD_ALT) => compare(h),                                   // Alt+C
        (0x2D, 0) if !right => {                                         // Insert on the left: toggle mark, step down
            let list = ST.with_borrow(|st| st.list);
            let i = put(list, LVM_GETNEXTITEM, usize::MAX, LVNI_FOCUSED as isize);
            if i >= 0 {
                let mut it: LVITEMW = std::mem::zeroed();
                it.stateMask = LVIS_SELECTED;
                let was = put(list, LVM_GETITEMSTATE, i as usize, LVIS_SELECTED as isize);
                it.state = if was & LVIS_SELECTED as isize != 0 { 0 } else { LVIS_SELECTED };
                put(list, LVM_SETITEMSTATE, i as usize, &it as *const _ as isize);
                let n = put(list, LVM_GETITEMCOUNT, 0, 0);
                if i + 1 < n {
                    let mut f: LVITEMW = std::mem::zeroed();
                    f.stateMask = LVIS_FOCUSED;
                    f.state = LVIS_FOCUSED;
                    put(list, LVM_SETITEMSTATE, (i + 1) as usize, &f as *const _ as isize);
                    put(list, LVM_ENSUREVISIBLE, (i + 1) as usize, 0);
                }
            }
        }
        (0x6B, 0) | (0xBB, 0) => mask_select(h, right, true),
        (0x6D, 0) | (0xBD, 0) => mask_select(h, right, false),
        (0x72, MOD_CONTROL) => { D.with_borrow_mut(|d| d.sort = 0); refresh(); }
        (0x73, MOD_CONTROL) => { D.with_borrow_mut(|d| d.sort = 1); refresh(); }
        (0x74, MOD_CONTROL) => { D.with_borrow_mut(|d| d.sort = 2); refresh(); }
        (0x75, MOD_CONTROL) => { D.with_borrow_mut(|d| d.sort = 3); refresh(); }
        _ if right => return right_key(h, vk, mods),
        _ => return false,
    }
    let _ = (ctrl, alt, shift);
    true
}

unsafe fn right_key(h: HWND, vk: u32, mods: u32) -> bool {
    match (vk, mods) {
        (0x26, 0) => move_cursor(-1),
        (0x28, 0) => move_cursor(1),
        (0x24, 0) => { D.with_borrow_mut(|d| d.cursor = 0); repaint(); }
        (0x23, 0) => { D.with_borrow_mut(|d| d.cursor = d.rows.len().saturating_sub(1)); repaint(); }
        (0x21, 0) => move_cursor(-15),
        (0x22, 0) => move_cursor(15),
        (0x0D, 0) => open_cursor(h),
        (0x08, 0) => if let Some(p) = right_dir().parent().map(Path::to_path_buf) { set_right(p); },
        (0x2D, 0) => { // Insert: mark and step down
            D.with_borrow_mut(|d| {
                if let Some(r) = d.rows.get(d.cursor).filter(|r| r.name != "..") {
                    if !d.marked.remove(&r.name) { d.marked.insert(r.name.clone()); }
                }
                d.cursor = (d.cursor + 1).min(d.rows.len().saturating_sub(1));
            });
            repaint();
        }
        (0x41, MOD_CONTROL) => { D.with_borrow_mut(|d| d.marked = d.rows.iter().filter(|r| r.name != "..").map(|r| r.name.clone()).collect()); repaint(); }
        (0x2E, 0) => { let paths = right_paths(); if !paths.is_empty() { delete_in_background(h, &paths); } }
        _ => return false,
    }
    true
}

/// Timer: right folder changed on disk -> refresh; quick view follows the left selection.
pub(crate) fn tick() {
    // Plugin removed while this window is open: drop back to one pane by ourselves.
    if D.with_borrow(|d| d.on) && !installed() {
        D.with_borrow_mut(|d| { d.on = false; d.right_active = false; });
        let root = D.with_borrow(|d| unsafe { GetAncestor(d.panel, GA_ROOT) });
        if !root.is_null() {
            let mut cr: RECT = unsafe { std::mem::zeroed() };
            unsafe { GetClientRect(root, &mut cr); ui::layout_children(cr.right, cr.bottom); InvalidateRect(root, ptr::null(), 0); }
        }
        return;
    }
    if !on() { return; }
    let (dir, stamp) = D.with_borrow(|d| (d.dir.clone(), d.stamp));
    let now = fs::metadata(&dir).and_then(|m| m.modified()).ok();
    if now != stamp { refresh(); }
    if quick() {
        let sel = selected().2;
        if D.with_borrow(|d| d.seen_sel != sel) {
            D.with_borrow_mut(|d| d.seen_sel = sel);
            repaint();
        }
    }
}

