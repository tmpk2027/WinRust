//! DNR command line, mask select and help text.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;

#[cfg(test)]
pub(crate) fn mask_match(mask: &str, name: &str) -> bool {
    mask_match_low(&mask.to_lowercase(), name)
}
/// `m` already lowercase: a whole list is matched without re-lowering the mask per row.
fn mask_match_low(m: &str, name: &str) -> bool {
    let n = name.to_lowercase();
    if m == "*.*" || m == "*" { return true; }
    if let Some(rest) = m.strip_prefix("*.") { return n.rsplit('.').next() == Some(rest) && n.contains('.'); }
    if m.len() > 2 && m.starts_with('*') && m.ends_with('*') { return n.contains(&m[1..m.len() - 1]); }
    if let Some(rest) = m.strip_suffix('*') { return n.starts_with(rest); }
    if let Some(rest) = m.strip_prefix('*') { return n.ends_with(rest); }
    m == n
}
pub(crate) fn mask_select(h: HWND, _right: bool, mark: bool) {
    let Some(mask) = ask(h, if mark { t!("Выбрать по маске", "Select by mask", zh: "按掩码选择", tw: "依遮罩選取") } else { t!("Снять выбор по маске", "Unselect by mask", zh: "按掩码取消选择", tw: "依遮罩取消選取") }, "*.*") else { return };
    let mask = mask.trim().to_lowercase();
    let paths: Vec<PathBuf> = if mark {
        // search rows carry the full path in `name`: the mask matches the file name, as unmark does
        ST.with_borrow(|st| st.rows.iter()
            .filter(|r| !r.hdr && mask_match_low(&mask, r.name.rsplit('\\').next().unwrap_or(&r.name)))
            .map(|r| crate::exact::row_path(&st.dir, &r.name)).collect())
    } else {
        selected().2.into_iter().filter(|p| !mask_match_low(&mask, &p.file_name().unwrap_or_default().to_string_lossy())).collect()
    };
    unsafe { select_paths(&paths) };
}

pub(crate) fn help(h: HWND) {
    let text = t!(
        "Слева диски закреплены: щелчок открывает диск справа, папки ходят справа как обычно\nTab — диски/список · F1 помощь · F2 имя · F3 смотр · F4 правка\nF5 копия · F6 перенос · F7 папка · F8 удалить · F9 меню · F10 выход\nAlt+F1/F2 — диск · Alt+F5 — ZIP · Shift+F2 — распаковать\nCtrl+O — панель дисков вкл/выкл · Ctrl+R — обновить · +/- — выбор по маске\nAlt+F7 — поиск сверху: text: внутри файлов, all: имена+внутри\nAlt+J — терминал · Ctrl+Enter — имя в командную строку",
        "Drives are fixed on the left: click one to open it on the right, folders navigate there as usual\nTab drives/list · F1 help · F2 rename · F3 view · F4 edit\nF5 copy · F6 move · F7 mkdir · F8 delete · F9 menu · F10 quit\nAlt+F1/F2 drive · Alt+F5 pack ZIP · Shift+F2 unpack\nCtrl+O drive rail on/off · Ctrl+R refresh · +/- select by mask\nAlt+F7 top search: text: inside files, all: names+inside\nAlt+J terminal · Ctrl+Enter puts the name on the command line",
        zh: "左边盘符固定不动：点盘符在右边打开，文件夹在右边按正常管理器逻辑进出\nTab 盘符栏/列表 · F1 帮助 · F2 重命名 · F3 查看 · F4 编辑\nF5 复制 · F6 移动 · F7 新建文件夹 · F8 删除 · F9 菜单 · F10 退出\nAlt+F1/F2 选驱动器 · Alt+F5 打包 ZIP · Shift+F2 解压\nCtrl+O 盘符栏开关 · Ctrl+R 刷新 · +/- 按掩码选择\nAlt+F7 上方搜索：text:全文 · all:文件名+全文\nAlt+J 终端 · Ctrl+Enter 把文件名放进命令栏",
        tw: "左邊磁碟機固定不動：點磁碟機在右邊開啟，資料夾在右邊按正常檔案總管邏輯進出\nTab 磁碟機欄/清單 · F1 說明 · F2 重新命名 · F3 檢視 · F4 編輯\nF5 複製 · F6 移動 · F7 新增資料夾 · F8 刪除 · F9 選單 · F10 結束\nAlt+F1/F2 選磁碟機 · Alt+F5 打包 ZIP · Shift+F2 解壓縮\nCtrl+O 磁碟機欄開關 · Ctrl+R 重新整理 · +/- 依遮罩選取\nAlt+F7 上方搜尋：text:全文 · all:檔名+全文\nAlt+J 終端機 · Ctrl+Enter 把檔名放進命令列");
    unsafe { MessageBoxW(h, w(text).as_ptr(), w("DNR").as_ptr(), MB_ICONINFORMATION) };
}

pub(crate) fn history(cmd: HWND, up: bool) {
    let text = D.with_borrow_mut(|d| {
        if d.history.is_empty() { return None; }
        d.hist_pos = if up { d.hist_pos.saturating_sub(1) } else { (d.hist_pos + 1).min(d.history.len()) };
        d.history.get(d.hist_pos).cloned()
    });
    unsafe { SetWindowTextW(cmd, w(text.as_deref().unwrap_or("")).as_ptr()); }
}

/// Command line Enter: `cd` moves the active panel, anything else runs in a console there.
pub(crate) unsafe fn run_command(h: HWND) {
    let cmd = D.with_borrow(|d| d.cmd);
    let mut buf = vec![0u16; 2048];
    let n = GetWindowTextW(cmd, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
    let line = String::from_utf16_lossy(&buf[..n]).trim().to_string();
    if line.is_empty() { return; }
    D.with_borrow_mut(|d| {
        if d.history.last() != Some(&line) { d.history.push(line.clone()); }
        if d.history.len() > 100 { d.history.drain(..d.history.len() - 100); }
        d.hist_pos = d.history.len();
    });
    SetWindowTextW(cmd, w("").as_ptr());
    let dir = cur_dir();
    // `cd ..`, `cd /d D:\\x`, `cd\\` (drive root) and a bare `D:` all move the list, as in cmd/DNR
    let cd_rest = line.strip_prefix("cd ").map(str::trim)
        .or_else(|| (line == "cd..").then_some(".."))
        .or_else(|| (line == "cd\\" || line == "cd/").then_some("\\"))
        .or_else(|| (line.len() == 2 && line.as_bytes()[1] == b':' && line.as_bytes()[0].is_ascii_alphabetic()).then_some(line.as_str()));
    if let Some(rest) = cd_rest {
        let rest = rest.strip_prefix("/d ").or_else(|| rest.strip_prefix("/D ")).unwrap_or(rest);
        let target = rest.trim().trim_matches('"');
        let dest = if target == ".." { dir.parent().map(Path::to_path_buf) }
            else if target == "\\" || target == "/" { drive_of(&dir).map(|d| PathBuf::from(format!("{d}:\\"))) }
            else if target.len() == 2 && target.as_bytes()[1] == b':' { Some(PathBuf::from(format!("{target}\\"))) }
            else if Path::new(target).is_absolute() { Some(PathBuf::from(target)) }
            else { Some(dir.join(target)) };
        match dest.filter(|p| p.is_dir()) {
            Some(p) => go(h, p),
            None => warn(h, &not_opened_text(Path::new(target), "")),
        }
        repaint();
        return;
    }
    use std::os::windows::process::CommandExt;
    let spawned = std::process::Command::new(winrust_common::launch::system_program("cmd.exe"))
        .raw_arg("/K").raw_arg(&line).current_dir(if dir.is_dir() { dir.as_path() } else { Path::new(r"C:\") }).spawn();
    if let Err(e) = spawned { warn(h, &e.to_string()); }
}

#[cfg(test)]
mod tests {
    use super::mask_match;
    #[test]
    fn masks() {
        assert!(mask_match("*.txt", "a.TXT"));
        assert!(!mask_match("*.txt", "a.zip"));
        assert!(mask_match("*.*", "anything"));
        assert!(mask_match("rep*", "report.pdf"));
        assert!(mask_match("*2026*", "x2026y"));
        assert!(mask_match("a.txt", "A.txt"));
        assert!(mask_match("rep*", "report.pdf") && !mask_match("rep*", "xreport.pdf"));
    }
}
