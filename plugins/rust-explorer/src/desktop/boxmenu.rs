//! Desktop right-click entries for folder boxes and tab merging (ids 340..=899),
//! split out of groups.rs for the ADR line ceiling. Picking a pair under
//! "Merge boxes into tabs" merges those two boxes; merging again adds more tabs.

use super::*;
use super::groups::GroupsCfg;

/// Folder-box and merge rows appended to the desktop View menu.
pub(crate) unsafe fn append(view: HMENU, cfg: &GroupsCfg) {
    unsafe { crate::menu::item(view, 340, "\u{E8B7}", t!("Закрепить папку коробкой…", "Pin a folder as a box…", zh: "把已有文件夹钉成盒子…", tw: "把已有資料夾釘成盒子…"), false); }
    if !cfg.folders.is_empty() {
        let sub = unsafe { CreatePopupMenu() };
        for (i, f) in cfg.folders.iter().take(19).enumerate() {
            unsafe { crate::menu::item(sub, 341 + i, "\u{E74D}", &format!("{} ({})", f.name, f.path), false); }
        }
        unsafe { crate::menu::submenu(view, "\u{E74D}", t!("Убрать коробку папки (файлы не трогаем)", "Remove folder box (files untouched)", zh: "移除文件夹盒子（不删原文件）", tw: "移除資料夾盒子（不刪原檔案）"), sub); }
}
if cfg.enabled {
    let defs = groups::all_defs(cfg);
    let mem = super::folderbox::members(cfg, &defs);
    if mem.len() >= 2 && mem.len() <= 20 {
        let sub = unsafe { CreatePopupMenu() };
        for (a, &ma) in mem.iter().enumerate() {
            let inner = unsafe { CreatePopupMenu() };
            for (b, &mb) in mem.iter().enumerate() {
                if a != b {
                    unsafe { crate::menu::item(inner, 400 + a.min(b) * 24 + a.max(b), "\u{E8B7}", &super::folderbox::member_name(cfg, &defs, mb), false); }
                }
            }
            unsafe { crate::menu::submenu(sub, "\u{E8B7}", &super::folderbox::member_name(cfg, &defs, ma), inner); }
        }
        unsafe { crate::menu::submenu(view, "\u{E8B7}", t!("Объединить коробки вкладками", "Merge boxes into tabs", zh: "合并盒子成标签页", tw: "合併盒子成頁籤"), sub); }
    }
    if !cfg.merges.is_empty() {
        let sub = unsafe { CreatePopupMenu() };
        for (i, keys) in cfg.merges.iter().take(19).enumerate() {
            let names: Vec<String> = keys.iter().map(|k| k.strip_prefix("folder:").map(|p| Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.into())).unwrap_or_else(|| k.clone())).collect();
            unsafe { crate::menu::item(sub, 380 + i, "\u{E8B7}", &names.join(" + "), false); }
        }
        unsafe { crate::menu::submenu(view, "\u{E8B7}", t!("Разъединить вкладки", "Split merged tabs", zh: "拆开合并的标签页", tw: "拆開合併的頁籤"), sub); }
    }
}
}

/// Handle ids 340..=899 from groups::menu_pick.
pub(crate) fn pick(h: HWND, id: i32) {
    match id {
        340 => super::folderbox::add_folder_box(h),
        341..=359 => super::folderbox::remove_folder_box((id - 341) as usize),
        380..=399 => {
            let mut cfg = groups::load_cfg();
            if let Some(keys) = cfg.merges.get((id - 380) as usize).cloned() {
                if let Some(first) = keys.first() { super::folderbox::unmerge(&mut cfg, &first.clone()); }
                groups::save_cfg(&cfg);
                desk::relayout(ST.with_borrow(|st| st.list));
            }
        }
        400..=899 => {
            let mut cfg = groups::load_cfg();
            let defs = groups::all_defs(&cfg);
            let mem = super::folderbox::members(&cfg, &defs);
            let (a, b) = (((id - 400) / 24) as usize, ((id - 400) % 24) as usize);
            if let (Some(&ma), Some(&mb)) = (mem.get(a), mem.get(b)) {
                super::folderbox::merge_members(&mut cfg, &defs, ma, mb);
                groups::save_cfg(&cfg);
                desk::relayout(ST.with_borrow(|st| st.list));
            }
        }
        _ => {}
    }
}
