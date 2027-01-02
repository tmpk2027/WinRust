//! Desktop smart grouping (optional, off by default): icons are classified into glass
//! group boxes — apps, folders, documents, images, media, archives, scripts, other —
//! plus user-made groups
//! (name + extension/keyword rules in `desktop-groups.txt`). Grouped positions are
//! computed, never saved over the user's own layout: turning it off restores the
//! desktop exactly as it was. Pure classification/layout here; drawing in desk_alpha.

use super::*;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GroupDef {
    pub name: String,
    pub exts: Vec<String>,
    pub keys: Vec<String>,
    pub collapsed: bool,
    pub custom: bool,
    pub partition: bool, // a named empty-capable box: manual assignment only, no rules
}

/// A real folder pinned as a desktop box (mapped in place, never moved).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FolderDef { pub name: String, pub path: String }

#[derive(Clone, Debug, Default)]
pub(crate) struct GroupsCfg {
    pub enabled: bool,
    pub auto_organize: bool,
    pub custom: Vec<GroupDef>,
    pub collapsed: Vec<String>,
    pub manual: HashMap<String, String>, // icon name (lower) -> group name
    pub pos: HashMap<String, (i32, i32)>, // box key -> dragged box position (grid col, row)
    pub folders: Vec<FolderDef>, // mapped real-folder boxes
    pub merges: Vec<Vec<String>>, // tab-merged boxes: member keys per unit
    pub active_tab: HashMap<String, String>, // unit key -> active member key
    pub widgets: Vec<super::widgets::WidgetDef>, // desktop widgets, one per kind
    pub partitions: Vec<String>, // named partitions, shown even when empty
    pub sizes: HashMap<String, (i32, i32)>, // box key -> dragged box size (cols, rows incl. title)
    pub loose: HashMap<String, (i32, i32)>, // icon name (lower) -> scattered cell outside every box
    pub boxes_hidden: bool, // all boxes hidden (blank double-click); icons scatter to saved places
}

pub(crate) fn groups_file() -> PathBuf { icons_marker().with_file_name("desktop-groups.txt") }

fn builtin_defs() -> Vec<GroupDef> {
    let mk = |name: &str| GroupDef { name: name.into(), exts: vec![], keys: vec![], collapsed: false, custom: false, partition: false };
    vec![
        mk(t!("Приложения", "Apps", zh: "应用", tw: "應用程式")),
        mk(t!("Папки", "Folders", zh: "文件夹", tw: "資料夾")),
        mk(t!("Документы", "Documents", zh: "文档", tw: "文件")),
        mk(t!("Изображения", "Images", zh: "图片", tw: "圖片")),
        mk(t!("Медиа", "Media", zh: "媒体", tw: "媒體")),
        mk(t!("Архивы", "Archives", zh: "压缩包", tw: "壓縮檔")),
        mk(t!("Скрипты", "Scripts", zh: "脚本", tw: "指令碼")),
        mk(t!("Прочее", "Other", zh: "其他", tw: "其他")),
    ]
}

pub(crate) fn load_cfg() -> GroupsCfg {
    let mut cfg = GroupsCfg::default();
    let text = fs::read_to_string(groups_file()).unwrap_or_default();
    for line in text.lines() {
        let mut p = line.splitn(2, '\t');
        match (p.next(), p.next()) {
            (Some("enabled"), Some(v)) => cfg.enabled = v.trim() == "1",
            (Some("auto"), Some(v)) => cfg.auto_organize = v.trim() == "1",
            (Some("group"), Some(v)) => {
                let f: Vec<&str> = v.split('|').collect();
                if f.len() >= 3 && !f[0].trim().is_empty() {
                    cfg.custom.push(GroupDef {
                        name: f[0].trim().into(),
                        exts: f[1].split(',').map(|s| s.trim().trim_start_matches('.').to_lowercase()).filter(|s| !s.is_empty()).collect(),
                        keys: f[2].split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect(),
                        collapsed: false,
                        custom: true,
                        partition: false,
                    });
                }
            }
            (Some("collapsed"), Some(v)) => cfg.collapsed.push(v.trim().into()),
            (Some("manual"), Some(v)) => {
                if let Some((n, g)) = v.rsplit_once('|') { cfg.manual.insert(n.trim().to_lowercase(), g.trim().into()); }
            }
            (Some("folder"), Some(v)) => {
                if let Some((n, path)) = v.split_once('|') {
                    if !path.trim().is_empty() { cfg.folders.push(FolderDef { name: n.trim().into(), path: path.trim().into() }); }
                }
            }
            (Some("merge"), Some(v)) => {
                let keys: Vec<String> = v.split('|').map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect();
                if keys.len() >= 2 { cfg.merges.push(keys); }
            }
            (Some("tab"), Some(v)) => {
                if let Some((u, a)) = v.rsplit_once('|') { cfg.active_tab.insert(u.trim().into(), a.trim().into()); }
            }
            (Some("widget"), Some(v)) => {
                if let Some(w) = super::widgets::parse_line(v) {
                    if !cfg.widgets.iter().any(|x| x.kind == w.kind) { cfg.widgets.push(w); }
                }
            }
            (Some("pos"), Some(v)) => { if let Some((k, c, r)) = super::partition::parse_kcr(v) { cfg.pos.insert(k, (c, r)); } }
            (Some("partition"), Some(v)) => { if let Some(n) = super::partition::clean_name(v) { if !cfg.partitions.contains(&n) { cfg.partitions.push(n); } } }
            (Some("size"), Some(v)) => { if let Some((k, c, r)) = super::partition::parse_kcr(v) { cfg.sizes.insert(k, (c, r)); } }
            (Some("loose"), Some(v)) => { if let Some((k, c, r)) = super::partition::parse_kcr(v) { cfg.loose.insert(k.to_lowercase(), (c, r)); } }
            (Some("boxes-hidden"), Some(v)) => cfg.boxes_hidden = v.trim() == "1",
            _ => {}
        }
    }
    cfg
}

pub(crate) fn save_cfg(cfg: &GroupsCfg) {
    let mut out = format!("enabled\t{}\nauto\t{}\nboxes-hidden\t{}\n", u8::from(cfg.enabled), u8::from(cfg.auto_organize), u8::from(cfg.boxes_hidden));
    for g in &cfg.custom {
        out += &format!("group\t{}|{}|{}\n", g.name, g.exts.join(","), g.keys.join(","));
    }
    for c in &cfg.collapsed { out += &format!("collapsed\t{c}\n"); }
    for (n, g) in &cfg.manual { out += &format!("manual\t{n}|{g}\n"); }
    for (n, (c, r)) in &cfg.pos { out += &format!("pos\t{n}|{c}|{r}\n"); }
    for f in &cfg.folders { out += &format!("folder\t{}|{}\n", f.name, f.path); }
    for keys in &cfg.merges { out += &format!("merge\t{}\n", keys.join("|")); }
    for (u, a) in &cfg.active_tab { out += &format!("tab\t{u}|{a}\n"); }
    for w in &cfg.widgets { out += &super::widgets::format_line(w); }
    for n in &cfg.partitions { out += &format!("partition\t{n}\n"); }
    for (n, (c, r)) in &cfg.sizes { out += &format!("size\t{n}|{c}|{r}\n"); }
    for (n, (c, r)) in &cfg.loose { out += &format!("loose\t{n}|{c}|{r}\n"); }
    if let Some(parent) = groups_file().parent() { let _ = fs::create_dir_all(parent); }
    let _ = winrust_common::style::write_atomic_bytes(&groups_file(), out.as_bytes());
}

pub(crate) fn groups_enabled() -> bool { load_cfg().enabled }

/// Grouping is on and the boxes are not hidden: the grouped layout rules.
pub(crate) fn groups_active() -> bool { let cfg = load_cfg(); cfg.enabled && !cfg.boxes_hidden }

pub(crate) fn set_groups_enabled(on: bool) {
    let mut cfg = load_cfg();
    cfg.enabled = on;
    cfg.boxes_hidden = false; // turning grouping on always shows the boxes
    save_cfg(&cfg);
}

/// All groups in display order: custom first (their rules win), then named
/// partitions (manual only), then the built-ins (always the last eight).
pub(crate) fn all_defs(cfg: &GroupsCfg) -> Vec<GroupDef> {
    let mut defs = cfg.custom.clone();
    defs.extend(cfg.partitions.iter().map(|n| GroupDef { name: n.clone(), exts: vec![], keys: vec![], collapsed: false, custom: false, partition: true }));
    defs.extend(builtin_defs());
    for d in &mut defs { d.collapsed = cfg.collapsed.iter().any(|c| c == &d.name); }
    defs
}

const APP_EXTS: &[&str] = &["exe", "lnk", "url", "msi", "appref-ms", "com", "scr"];
const DOC_EXTS: &[&str] = &["txt", "md", "doc", "docx", "rtf", "odt", "pdf", "xls", "xlsx", "ppt", "pptx", "csv", "log", "ini", "json", "xml", "yaml", "yml", "toml", "epub"];
const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "bmp", "webp", "svg", "ico", "tif", "tiff", "heic", "avif"];
const MEDIA_EXTS: &[&str] = &["mp3", "wav", "flac", "ogg", "m4a", "aac", "mp4", "mkv", "avi", "mov", "webm", "wmv"];
const ARCHIVE_EXTS: &[&str] = &["zip", "7z", "rar", "tar", "gz", "bz2", "xz", "iso", "img"];
const SCRIPT_EXTS: &[&str] = &["bat", "cmd", "ps1", "py", "js", "ts", "vbs", "sh", "rb", "pl", "lua", "ahk", "reg"];

fn ext_of(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Which group (index into `defs`) an icon belongs to. Manual assignment wins,
/// then custom rules, then the built-in kind. Pure.
pub(crate) fn classify(name: &str, is_dir: bool, defs: &[GroupDef], manual: &HashMap<String, String>) -> usize {
    if let Some(g) = manual.get(&name.to_lowercase()) {
        if let Some(i) = defs.iter().position(|d| &d.name == g) { return i; }
    }
    let (ext, lower) = (ext_of(name), name.to_lowercase());
    for (i, d) in defs.iter().enumerate() {
        if d.custom && ((!ext.is_empty() && d.exts.contains(&ext)) || d.keys.iter().any(|k| lower.contains(k))) {
            return i;
        }
    }
    let builtin = defs.len() - 8;
    if is_dir { return builtin + 1; }
    if APP_EXTS.contains(&ext.as_str()) { return builtin; }
    if DOC_EXTS.contains(&ext.as_str()) { return builtin + 2; }
    if IMAGE_EXTS.contains(&ext.as_str()) { return builtin + 3; }
    if MEDIA_EXTS.contains(&ext.as_str()) { return builtin + 4; }
    if ARCHIVE_EXTS.contains(&ext.as_str()) { return builtin + 5; }
    if SCRIPT_EXTS.contains(&ext.as_str()) { return builtin + 6; }
    builtin + 7
}

/// One laid-out box in grid cells: title row on top, icons below in columns.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BoxPlan {
    pub group: usize,
    pub col: i32,
    pub row: i32,
    pub cols: i32,
    pub rows: i32, // including the title row
    pub cells: Vec<(i32, i32)>, // per member, same order as input members
}

/// Desktop right-click "View" rows: toggle, per-group collapse, custom-group rules.
pub(crate) unsafe fn menu_append(view: HMENU) {
    let cfg = load_cfg();
    unsafe { crate::menu::sep(view); }
    unsafe { crate::menu::item(view, 88, "\u{E8B7}", t!("Умная группировка рабочего стола", "Desktop smart grouping", zh: "桌面智能分组", tw: "桌面智慧分組"), cfg.enabled); }
    unsafe { crate::menu::item(view, 326, "\u{E8B7}", t!("Автосортировка новых файлов", "Auto-organize new desktop files", zh: "自动归档新落桌面文件", tw: "自動歸檔新落桌面檔案"), cfg.auto_organize); }
    unsafe { crate::menu::item(view, 323, "\u{E8B7}", t!("Сортировка рабочего стола (предпросмотр)…", "Organize desktop (preview)…", zh: "整理桌面（先预览）…", tw: "整理桌面（先預覽）…"), false); }
    if super::organize::has_history() {
        unsafe { crate::menu::item(view, 324, "\u{E7A7}", t!("Отменить последнюю сортировку", "Undo last organization", zh: "撤销上次整理", tw: "復原上次整理"), false); }
    }
    if super::organize::organizer_root().is_some_and(|r| r.is_dir()) {
        unsafe { crate::menu::item(view, 325, "\u{E8B7}", t!("Открыть папку сортировки", "Open organizer folder", zh: "打开整理归档文件夹", tw: "開啟整理歸檔資料夾"), false); }
    }
    if cfg.enabled {
        unsafe { crate::menu::item(view, 321, "\u{E70D}", t!("Свернуть все группы (капсулы)", "Collapse all groups (capsules)", zh: "全部折叠成胶囊", tw: "全部摺疊成膠囊"), false); }
        unsafe { crate::menu::item(view, 322, "\u{E70E}", t!("Развернуть все группы", "Expand all groups", zh: "全部展开", tw: "全部展開"), false); }
        for (i, d) in all_defs(&cfg).iter().enumerate() {
            unsafe { crate::menu::item(view, 300 + i, "\u{E70D}", &format!("{} — {}", d.name, t!("свернуть", "collapse", zh: "折叠", tw: "摺疊")), d.collapsed); }
        }
        unsafe { crate::menu::item(view, 89, "\u{E710}", t!("Своя группа (правила)…", "Custom group (rules)…", zh: "自己建组（编辑规则）…", tw: "自建群組（編輯規則）…"), false); }
    }
    unsafe { super::boxmenu::append(view, &cfg) };
}

pub(crate) fn menu_pick(h: HWND, id: i32) {
    match id {
        88 => { set_groups_enabled(!groups_enabled()); desk::relayout(ST.with_borrow(|st| st.list)); }
        321 | 322 => {
            let mut cfg = load_cfg();
            cfg.collapsed = if id == 321 {
                let mut c: Vec<String> = all_defs(&cfg).iter().map(|d| d.name.clone()).collect();
                c.extend(cfg.folders.iter().map(|f| super::folderbox::folder_key(&f.path)));
                c
            } else { Vec::new() };
            save_cfg(&cfg);
            desk::relayout(ST.with_borrow(|st| st.list));
        }
        326 => { let mut cfg = load_cfg(); cfg.auto_organize = !cfg.auto_organize; save_cfg(&cfg); }
        323 => super::organize::preview_and_apply(h),
        324 => super::organize::undo_last(h),
        325 => super::organize::open_root(),
        89 => {
            // seed an example custom group once, then open the rules file for editing
            let mut cfg = load_cfg();
            if cfg.custom.is_empty() {
                cfg.custom.push(GroupDef { name: t!("Моя группа", "My group", zh: "我的组", tw: "我的群組").into(), exts: vec!["pdf".into()], keys: vec![], collapsed: false, custom: true, partition: false });
                save_cfg(&cfg);
            }
            let _ = std::process::Command::new(winrust_common::launch::system_program("notepad.exe")).arg(groups_file()).spawn();
        }
        340..=999 => super::boxmenu::pick(h, id),
        _ => {
            let mut cfg = load_cfg();
            if let Some(d) = all_defs(&cfg).get((id - 300) as usize) {
                if cfg.collapsed.contains(&d.name) { cfg.collapsed.retain(|c| c != &d.name); } else { cfg.collapsed.push(d.name.clone()); }
                save_cfg(&cfg);
                desk::relayout(ST.with_borrow(|st| st.list));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defs() -> Vec<GroupDef> { all_defs(&GroupsCfg::default()) }

    #[test]
    fn classify_builtin_kinds() {
        let (d, m) = (defs(), HashMap::new());
        assert_eq!(d[classify("WeChat.lnk", false, &d, &m)].name, d[0].name);
        assert_eq!(classify("Work", true, &d, &m), 1);
        assert_eq!(classify("notes.txt", false, &d, &m), 2);
        assert_eq!(classify("report.docx", false, &d, &m), 2);
        assert_eq!(classify("photo.png", false, &d, &m), 3);
        assert_eq!(classify("song.mp3", false, &d, &m), 4);
        assert_eq!(classify("clip.mp4", false, &d, &m), 4);
        assert_eq!(classify("backup.zip", false, &d, &m), 5);
        assert_eq!(classify("backup.bat", false, &d, &m), 6);
        assert_eq!(classify("tool.py", false, &d, &m), 6);
        assert_eq!(classify("mystery.xyz", false, &d, &m), 7);
    }

    #[test]
    fn custom_rules_and_manual_win() {
        let mut cfg = GroupsCfg::default();
        cfg.custom.push(GroupDef { name: "Invoices".into(), exts: vec!["pdf".into()], keys: vec!["invoice".into()], collapsed: false, custom: true, partition: false });
        let d = all_defs(&cfg);
        assert_eq!(classify("a.pdf", false, &d, &cfg.manual), 0);
        assert_eq!(classify("invoice-2026.txt", false, &d, &cfg.manual), 0);
        cfg.manual.insert("a.pdf".into(), d[3].name.clone());
        assert_eq!(classify("a.pdf", false, &d, &cfg.manual), 3);
    }

}
