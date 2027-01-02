//! DNR actions: F keys on the main (right) list, the drive rail keys, mask select, command line.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use super::cmd::{help, mask_select};
use winrust_common::shortcuts::{ALL, MOD_ALT, MOD_CONTROL, MOD_SHIFT, Tool};

const VK_TAB: u32 = 0x09;
fn user_took(vk: u32, mods: u32) -> bool {
    // a shortcut the user remapped onto this key wins over the DNR meaning
    let table = winrust_common::shortcuts::snapshot();
    ALL.iter().any(|&a| a.tool() == Tool::Explorer && table[a as usize].matches(mods, vk) && a.default() != table[a as usize])
}
fn active_paths() -> Vec<PathBuf> { selected().2 }
fn cursor_or_selected() -> Option<PathBuf> { selected().2.into_iter().next() }

pub(crate) fn move_cursor(by: i32) {
    D.with_borrow_mut(|d| {
        let n = d.drives.len();
        if n > 0 { d.cursor = (d.cursor as i32 + by).clamp(0, n as i32 - 1) as usize; }
    });
    repaint();
}
/// Context menu for the main list selection (F9).
pub(crate) unsafe fn right_menu(h: HWND) {
    let paths = right_paths();
    if paths.is_empty() { return; }
    item_menu_with(h, &cur_dir(), &paths, None, Some(rename_right));
    refresh();
}

fn transfer_prompt(h: HWND, cut: bool) {
    let paths = active_paths();
    if paths.is_empty() { return; }
    let dest0 = cur_dir();
    if this_pc(&dest0) || zipx::split_zip(&dest0).is_some() {
        return warn(h, t!("Сначала откройте папку справа", "Open a folder on the right first", zh: "先在右边打开一个文件夹", tw: "先在右邊開啟一個資料夾"));
    }
    let title = if cut {
        tf!("Перенести {} элемент(ов) в:", "Move {} item(s) to:", zh: "移动 {} 项到：", tw: "移動 {} 個項目到：", paths.len())
    } else {
        tf!("Копировать {} элемент(ов) в:", "Copy {} item(s) to:", zh: "复制 {} 项到：", tw: "複製 {} 個項目到：", paths.len())
    };
    let initial = if ui::in_collection() && !cut { "collection:".to_string() } else { dest0.display().to_string() };
    let Some(dest) = ask(h, &title, &initial) else { return };
    let dest_text = dest.trim().trim_matches('"').to_string();
    // F5 from a collection: "collection:Name" (or an existing collection's name) joins references
    // to that collection; a real folder gets a real copy. F6 never reaches here from a collection.
    if !cut {
        let named = ["collection:", "collection：", "集合:", "集合："].iter()
            .find_map(|p| dest_text.strip_prefix(p)).map(str::trim)
            .or_else(|| (!Path::new(&dest_text).is_dir()
                && crate::collections::list().is_ok_and(|all| all.iter().any(|c| c.name.eq_ignore_ascii_case(&dest_text))))
                .then_some(dest_text.as_str()));
        if let Some(name) = named {
            if name.is_empty() {
                return warn(h, t!("Напишите имя коллекции после collection:", "Write a collection name after collection:", ja: "collection: の後にコレクション名を書いてください", pt: "Escreva um nome de coleção após collection:", zh: "请在 collection: 后面写集合名", es: "Escribe un nombre de colección tras collection:", de: "Sammlungsname nach collection: schreiben", fr: "Écrivez un nom de collection après collection :", tr: "collection: sonrasına koleksiyon adı yazın", tw: "請在 collection: 後面寫集合名稱", ko: "collection: 뒤에 컬렉션 이름을 쓰세요", uk: "Напишіть ім’я колекції після collection:"));
            }
            collection_add_named(h, name, &paths);
            return;
        }
    }
    let dest = PathBuf::from(&dest_text);
    if !dest.is_dir() {
        let q = tf!("Папки «{}» нет. Создать её?", "Folder \"{}\" does not exist. Create it?", zh: "文件夹「{}」不存在，要创建吗？", tw: "資料夾「{}」不存在，要建立嗎？", dest.display());
        if unsafe { MessageBoxW(h, w(&q).as_ptr(), w("WinRust Explorer").as_ptr(), MB_YESNO | MB_ICONQUESTION) } != IDYES { return; }
        if let Err(e) = fs::create_dir_all(&dest) { return warn(h, &e.to_string()); }
    }
    if paths.iter().any(|p| dest.starts_with(p) && p.is_dir()) {
        return warn(h, t!("Нельзя копировать папку в неё саму", "Cannot copy a folder into itself", zh: "不能把文件夹复制到它自己里面", tw: "不能把資料夾複製到它自己裡面"));
    }
    transfer(h, paths, dest, cut);
    after_job(h);
    refresh();
}

fn mkdir_prompt(h: HWND) {
    if ui::in_collection() { return collection_new(h); } // F7 here makes a collection, not a folder
    let dir = cur_dir();
    if this_pc(&dir) || zipx::split_zip(&dir).is_some() { return; }
    let Some(name) = ask(h, t!("Новая папка", "New folder", zh: "新建文件夹", tw: "新增資料夾"), new_folder_label()) else { return };
    let name = name.trim();
    if name.is_empty() || name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
        return warn(h, bad_name_text());
    }
    match make_named_folder(&dir, name) {
        Ok(_) => {
            let name = name.to_string();
            reload_then(h, move || select_row(&name));
        }
        Err(e) => warn(h, &e),
    }
}

pub(crate) fn rename_right(h: HWND) {
    if let Some(name) = ui::collection_name() { return rename_collection(h, &name); }
    let Some(path) = cursor_path() else { return };
    let old = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let Some(name) = ask(h, t!("Переименовать", "Rename", zh: "重命名", tw: "重新命名"), &old) else { return };
    let name = name.trim();
    if name.is_empty() || name == old { return; }
    if name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) { return warn(h, bad_name_text()); }
    let dest = cur_dir().join(name);
    if dest.exists() { return warn(h, t!("Такое имя уже есть", "That name already exists", zh: "这个名字已经有了", tw: "這個名稱已經有了")); }
    match fs::rename(&path, &dest) {
        Ok(()) => { record_rename(&path, Some(name)); refresh(); }
        Err(e) => warn(h, &e.to_string()),
    }
}

pub(crate) fn drive_menu(h: HWND) {
    // the rail's list is current (device change refreshes it): no fresh inventory per Alt+F1
    let drives = D.with_borrow(|d| d.drives.clone());
    let drives = if drives.is_empty() { ui::drive_inventory() } else { drives };
    if drives.is_empty() { return; }
    let id = unsafe {
        let m = CreatePopupMenu();
        for (i, d) in drives.iter().enumerate() { menu::item(m, i + 1, "\u{E7F4}", &d.title, false); }
        menu::track(h, m)
    };
    if id > 0 {
        go(h, PathBuf::from(&drives[id as usize - 1].root));
        focus_left();
        refresh();
    }
}

/// One DNR key from the main list. True when consumed.
pub(crate) unsafe fn key(h: HWND, vk: u32, mods: u32, _right: bool) -> bool {
    if desk() { return false; }
    if mods == MOD_CONTROL && vk == 0x4F && !user_took(vk, mods) { toggle(h); return true; } // Ctrl+O
    if !on() { return false; }
    if user_took(vk, mods) { return false; }
    // in a collection F6 (move), Alt+F5 (pack here) and Shift+F2 (unpack here) would move
    // originals or write into the folder behind the references; F5 copies (to a folder for
    // real, to another collection as references) and F7 makes a new collection
    if ui::in_collection() && matches!((vk, mods), (0x75, 0) | (0x74, MOD_ALT) | (0x71, MOD_SHIFT)) {
        collection_readonly(h);
        return true;
    }
    match (vk, mods) {
        (VK_TAB, 0) | (VK_TAB, MOD_SHIFT) => focus_right(),
        (0x70, 0) => help(h),                                            // F1
        (0x71, 0) => batch_rename::start(h),                             // F2
        (0x72, 0) => if let Some(p) = cursor_or_selected() { view_file(h, &p); } // F3
        (0x73, 0) => if let Some(p) = cursor_or_selected().filter(|p| p.is_file()) { run_verb(h, &p, "edit"); } // F4
        (0x74, 0) => transfer_prompt(h, false),                           // F5
        (0x75, 0) => transfer_prompt(h, true),                            // F6
        (0x76, 0) => mkdir_prompt(h),                                    // F7
        (0x77, 0) => { let paths = active_paths(); if !paths.is_empty() { delete_in_background(h, &paths); } } // F8
        (0x78, 0) => right_menu(h),                                      // F9
        (0x79, 0) => { PostMessageW(h, WM_CLOSE, 0, 0); }                // F10
        (0x70, MOD_ALT) | (0x71, MOD_ALT) => drive_menu(h),
        (0x74, MOD_ALT) => {                                             // Alt+F5 pack ZIP here
            let paths = active_paths();
            if !paths.is_empty() && !this_pc(&cur_dir()) {
                let base = if paths.len() == 1 { paths[0].file_stem().unwrap_or_default().to_string_lossy().into_owned() } else { "Archive".into() };
                let dest = jobs::free_name(&cur_dir(), &format!("{base}.zip"), false);
                jobs::zip(h as isize, paths, dest);
                after_job(h);
            }
        }
        (0x71, MOD_SHIFT) => {                                           // Shift+F2 unpack here
            let paths: Vec<(PathBuf, PathBuf)> = active_paths().into_iter().map(|p| (p, cur_dir())).collect();
            if !paths.is_empty() { jobs::extract(h as isize, paths); after_job(h); }
        }
        (0x76, MOD_ALT) => search_focus(),                               // Alt+F7: top search
        (0x52, MOD_CONTROL) => { reload_kept(h); refresh(); }            // Ctrl+R
        (0x0D, MOD_CONTROL) => {                                         // Ctrl+Enter: name to command line
            if let Some(p) = cursor_or_selected() {
                let cmd = D.with_borrow(|d| d.cmd);
                let name = format!("\"{}\" ", p.file_name().unwrap_or_default().to_string_lossy());
                let len = GetWindowTextLengthW(cmd);
                SendMessageW(cmd, EM_SETSEL, len as usize, len as isize);
                SendMessageW(cmd, EM_REPLACESEL, 1, w(&name).as_ptr() as isize);
                SetFocus(cmd);
            }
        }
        (0x4A, MOD_ALT) => { let dir = cur_dir(); if dir.is_dir() { open_term(h, &dir); } } // Alt+J
        (0x2D, 0) => {                                                   // Insert: toggle mark, step down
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
        (0x6B, 0) | (0xBB, 0) => mask_select(h, false, true),
        (0x6D, 0) | (0xBD, 0) => mask_select(h, false, false),
        _ => return false,
    }
    true
}

/// Keys while the drive rail has focus: arrows pick a drive, Enter opens it on the right.
pub(crate) unsafe fn rail_key(h: HWND, vk: u32, mods: u32) -> bool {
    if mods == MOD_CONTROL && vk == 0x4F && !user_took(vk, mods) { toggle(h); return true; } // Ctrl+O
    if !on() || user_took(vk, mods) { return false; }
    match (vk, mods) {
        (VK_TAB, 0) | (VK_TAB, MOD_SHIFT) => focus_left(),
        (0x26, 0) => move_cursor(-1),
        (0x28, 0) => move_cursor(1),
        (0x24, 0) => { D.with_borrow_mut(|d| d.cursor = 0); repaint(); }
        (0x23, 0) => { D.with_borrow_mut(|d| d.cursor = d.drives.len().saturating_sub(1)); repaint(); }
        (0x0D, 0) => { let i = D.with_borrow(|d| d.cursor); open_drive(h, i); }
        (0x70, MOD_ALT) | (0x71, MOD_ALT) => drive_menu(h),
        (0x76, MOD_ALT) => search_focus(), // Alt+F7
        _ => return false,
    }
    true
}

/// Timer: the current drive moved -> repaint the rail.
pub(crate) fn tick() {
    if !on() { return; }
    let cur = cur_dir();
    if !D.with_borrow(|d| d.auto_done) && !cur.as_os_str().is_empty() {
        D.with_borrow_mut(|d| d.auto_done = true);
        let root = D.with_borrow(|d| unsafe { GetAncestor(d.panel, GA_ROOT) });
        // Only a This PC start is redirected (to the remembered folder, else the system
        // drive). An explicitly opened folder is never hijacked to the remembered one.
        let right = right_dir();
        if this_pc(&cur) && right.is_dir() && right != cur {
            go(root, right);
        } else if this_pc(&cur) {
            if let Some(sys) = system_drive() { go(root, sys); }
        }
        return;
    }
    if D.with_borrow(|d| d.seen_sel.first() != Some(&cur)) {
        D.with_borrow_mut(|d| d.seen_sel = vec![cur]);
        refresh_light();
    }
}
