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
unsafe { append_partitions(view, cfg) };
}

/// Handle ids 340..=999 from groups::menu_pick.
pub(crate) fn pick(h: HWND, id: i32) {
    match id {
        900..=999 => pick_partition(h, id),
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

// ---------- named partitions (ids 900..=999) and the box right-click menu ----------

fn new_partition_label() -> &'static str {
    t!("Новая область…", "New partition…", zh: "新建分区…", tw: "新增分區…")
}

fn relayout_desktop() {
    desk::relayout(ST.with_borrow(|st| st.list));
}

/// Partition rows in the desktop View menu: create, hide/show all boxes,
/// rename and delete submenus (deleting only unassigns its icons).
pub(crate) unsafe fn append_partitions(view: HMENU, cfg: &GroupsCfg) {
    unsafe { crate::menu::item(view, 900, "\u{E710}", new_partition_label(), false); }
    if !cfg.enabled { return; }
    let lbl = if cfg.boxes_hidden {
        t!("Показать все коробки", "Show all boxes", zh: "显示全部盒子", tw: "顯示全部盒子")
    } else {
        t!("Скрыть все коробки (двойной щелчок по пустому месту вернёт)", "Hide all boxes (double-click blank space to bring them back)", zh: "隐藏全部盒子（双击空白处恢复）", tw: "隱藏全部盒子（雙擊空白處恢復）")
    };
    unsafe { crate::menu::item(view, 901, "\u{E7B3}", lbl, cfg.boxes_hidden); }
    if cfg.partitions.is_empty() { return; }
    let rename = unsafe { CreatePopupMenu() };
    let delete = unsafe { CreatePopupMenu() };
    for (i, name) in cfg.partitions.iter().take(20).enumerate() {
        unsafe { crate::menu::item(rename, 910 + i, "\u{E8AC}", name, false); }
        unsafe { crate::menu::item(delete, 930 + i, "\u{E74D}", name, false); }
    }
    unsafe { crate::menu::submenu(view, "\u{E8AC}", t!("Переименовать область", "Rename partition", zh: "重命名分区", tw: "重新命名分區"), rename); }
    unsafe { crate::menu::submenu(view, "\u{E74D}", t!("Удалить область (значки вернутся по видам, файлы останутся)", "Delete partition (icons go back to their kinds, files stay)", zh: "删除分区（图标回分类，不删文件）", tw: "刪除分區（圖示回分類，不刪檔案）"), delete); }
}

/// Ask for a partition name and check it; None = cancelled or refused (said).
fn ask_name(h: HWND, title: &str, initial: &str, except: Option<&str>) -> Option<String> {
    let raw = crate::dnr::ask(h, title, initial)?;
    let cfg = groups::load_cfg();
    let defs = groups::all_defs(&cfg);
    match super::partition::clean_name(&raw).filter(|n| super::partition::name_ok(&cfg, &defs, n, except)) {
        Some(n) => Some(n),
        None => {
            warn(h, t!("Такая область или группа уже есть, или имя не подходит.", "That partition or group already exists, or the name does not fit.", zh: "已有同名分区或分组，或这个名字不能用。", tw: "已有同名分區或分組，或這個名稱不能用。"));
            None
        }
    }
}

fn new_partition(h: HWND) {
    let cfg = groups::load_cfg();
    if cfg.partitions.len() >= 24 {
        return warn(h, t!("Областей уже 24 — предел. Удалите одну, чтобы создать новую.", "There are already 24 partitions, the limit. Delete one to make a new one.", zh: "分区已经有 24 个，到上限了。删掉一个才能新建。", tw: "分區已經有 24 個，到上限了。刪掉一個才能新增。"));
    }
    let defs = groups::all_defs(&cfg);
    let base = super::partition::default_name(&cfg, &defs, t!("Новая область", "New partition", zh: "新分区", tw: "新分區"));
    let Some(name) = ask_name(h, new_partition_label(), &base, None) else { return };
    let mut cfg = groups::load_cfg();
    cfg.partitions.push(name);
    cfg.enabled = true; // partitions live in the smart-grouping layout
    cfg.boxes_hidden = false;
    groups::save_cfg(&cfg);
    relayout_desktop();
}

fn rename_partition(h: HWND, old: &str) {
    let Some(name) = ask_name(h, t!("Переименовать…", "Rename…", zh: "重命名…", tw: "重新命名…"), old, Some(old)) else { return };
    if name == old { return; }
    let mut cfg = groups::load_cfg();
    if super::partition::rename_group(&mut cfg, old, &name) {
        groups::save_cfg(&cfg);
        desk::rename_scroll(old, &name);
        relayout_desktop();
    }
}

fn delete_partition(h: HWND, name: &str) {
    let q = tf!("Удалить «{name}»? Значки вернутся в коробки по видам; файлы не трогаем.", "Delete \"{name}\"? Its icons go back to their kind boxes; no files are touched.", zh: "删除「{name}」？里面的图标回原来的分类盒子，不删任何文件。", tw: "刪除「{name}」？裡面的圖示回原來的分類盒子，不刪任何檔案。");
    if unsafe { MessageBoxW(h, w(&q).as_ptr(), w(new_partition_label()).as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) } != IDYES { return; }
    let mut cfg = groups::load_cfg();
    if super::partition::delete_group(&mut cfg, name) {
        groups::save_cfg(&cfg);
        desk::drop_scroll(name);
        relayout_desktop();
    }
}

/// Handle ids 900..=999 from groups::menu_pick.
pub(crate) fn pick_partition(h: HWND, id: i32) {
    match id {
        900 => new_partition(h),
        901 => {
            let mut cfg = groups::load_cfg();
            cfg.boxes_hidden = !cfg.boxes_hidden;
            groups::save_cfg(&cfg);
            relayout_desktop();
        }
        910..=929 => { if let Some(name) = groups::load_cfg().partitions.get((id - 910) as usize).cloned() { rename_partition(h, &name); } }
        930..=949 => { if let Some(name) = groups::load_cfg().partitions.get((id - 930) as usize).cloned() { delete_partition(h, &name); } }
        _ => {}
    }
}

/// Right-click menu of one box: collapse/expand, rename/delete a partition
/// (or rule group), remove a folder box, new partition, hide all, reset size.
pub(crate) fn box_menu(h: HWND, list: HWND, view: &desk::BoxView, at: POINT) {
    let cfg = groups::load_cfg();
    let editable = view.partition.clone().or_else(|| view.group.clone().filter(|g| cfg.custom.iter().any(|c| &c.name == g)));
    let id = unsafe {
        let m = CreatePopupMenu();
        let lbl = if view.collapsed || view.peeked {
            t!("Развернуть коробку", "Expand box", zh: "展开盒子", tw: "展開盒子")
        } else {
            t!("Свернуть коробку", "Collapse box", zh: "折叠盒子", tw: "摺疊盒子")
        };
        crate::menu::item(m, 1, if view.collapsed { "\u{E70E}" } else { "\u{E70D}" }, lbl, false);
        if editable.is_some() {
            crate::menu::item(m, 2, "\u{E8AC}", t!("Переименовать…", "Rename…", zh: "重命名…", tw: "重新命名…"), false);
            crate::menu::item(m, 3, "\u{E74D}", t!("Удалить (значки вернутся по видам, файлы останутся)", "Delete (icons go back to their kinds, files stay)", zh: "删除（图标回分类，不删文件）", tw: "刪除（圖示回分類，不刪檔案）"), false);
        }
        if view.folder.is_some() {
            crate::menu::item(m, 7, "\u{E8B7}", t!("Открыть папку", "Open folder", zh: "打开文件夹", tw: "開啟資料夾"), false);
            crate::menu::item(m, 3, "\u{E74D}", t!("Убрать коробку папки (файлы не трогаем)", "Remove folder box (files untouched)", zh: "移除文件夹盒子（不删原文件）", tw: "移除資料夾盒子（不刪原檔案）"), false);
        }
        crate::menu::sep(m);
        let focus_lbl = if desk::focus_key().as_deref() == Some(view.key.as_str()) {
            t!("Снять фокус с коробки", "Unfocus box", zh: "取消聚焦此盒", tw: "取消聚焦此盒")
        } else {
            t!("Фокус на этой коробке (остальные приглушить)", "Focus this box (dim the others)", zh: "聚焦此盒（其他盒子变暗）", tw: "聚焦此盒（其他盒子變暗）")
        };
        crate::menu::item(m, 8, "\u{E7B3}", focus_lbl, desk::focus_key().as_deref() == Some(view.key.as_str()));
        crate::menu::item(m, 4, "\u{E710}", new_partition_label(), false);
        crate::menu::item(m, 5, "\u{E7B3}", t!("Скрыть все коробки", "Hide all boxes", zh: "隐藏全部盒子", tw: "隱藏全部盒子"), false);
        if cfg.sizes.contains_key(&view.key) {
            crate::menu::item(m, 6, "\u{E740}", t!("Размер коробки: автоматически", "Box size: automatic", zh: "盒子大小恢复自动", tw: "盒子大小恢復自動"), false);
        }
        crate::menu::track_at(h, m, Some(at))
    };
    match id {
        1 => desk::toggle_collapsed(list, &view.key),
        2 => if let Some(name) = editable { rename_partition(h, &name); },
        3 => {
            if let Some(name) = editable { delete_partition(h, &name); }
            else if let Some(folder) = &view.folder {
                let cfg = groups::load_cfg();
                if let Some(i) = cfg.folders.iter().position(|f| Path::new(&f.path) == folder) {
                    super::folderbox::remove_folder_box(i);
                }
            }
        }
        4 => new_partition(h),
        5 => pick_partition(h, 901),
        6 => {
            let mut cfg = groups::load_cfg();
            cfg.sizes.remove(&view.key);
            groups::save_cfg(&cfg);
            relayout_desktop();
        }
        7 => if let Some(folder) = &view.folder { super::folderbox::open_path(h, folder); },
        8 => desk::toggle_focus(list, &view.key),
        _ => {}
    }
}
