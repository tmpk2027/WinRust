//! DNR command line, mask select, panel compare, help text and quick-view lines.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;

pub(crate) fn mask_match(mask: &str, name: &str) -> bool {
    let (m, n) = (mask.to_lowercase(), name.to_lowercase());
    if m == "*.*" || m == "*" { return true; }
    if let Some(rest) = m.strip_prefix("*.") { return n.rsplit('.').next() == Some(rest) && n.contains('.'); }
    if m.len() > 2 && m.starts_with('*') && m.ends_with('*') { return n.contains(&m[1..m.len() - 1]); }
    if let Some(rest) = m.strip_suffix('*') { return n.starts_with(rest); }
    if let Some(rest) = m.strip_prefix('*') { return n.ends_with(rest); }
    m == n
}
pub(crate) fn mask_select(h: HWND, right: bool, mark: bool) {
    let Some(mask) = ask(h, if mark { t!("Выбрать по маске", "Select by mask", zh: "按掩码选择", tw: "依遮罩選取") } else { t!("Снять выбор по маске", "Unselect by mask", zh: "按掩码取消选择", tw: "依遮罩取消選取") }, "*.*") else { return };
    if right {
        D.with_borrow_mut(|d| {
            for r in &d.rows {
                if r.name != ".." && mask_match(mask.trim(), &r.name) {
                    if mark { d.marked.insert(r.name.clone()); } else { d.marked.remove(&r.name); }
                }
            }
        });
        repaint();
    } else {
        let paths: Vec<PathBuf> = if mark {
            ST.with_borrow(|st| st.rows.iter()
                .filter(|r| !r.hdr && mask_match(mask.trim(), &r.name))
                .map(|r| crate::exact::row_path(&st.dir, &r.name)).collect())
        } else {
            selected().2.into_iter().filter(|p| !mask_match(mask.trim(), &p.file_name().unwrap_or_default().to_string_lossy())).collect()
        };
        unsafe { select_paths(&paths) };
    }
}

/// Compare panels: mark/select entries that are missing or differ (size or time) on the other side.
pub(crate) fn compare(h: HWND) {
    let left: Vec<(String, bool, u64, u64)> = ST.with_borrow(|st| st.rows.iter().filter(|r| !r.hdr)
        .map(|r| (r.name.to_lowercase(), r.dir, if r.size == SIZE_UNKNOWN { 0 } else { r.size }, r.time)).collect());
    let (mut rdiff, mut ldiff) = (Vec::new(), Vec::new());
    D.with_borrow_mut(|d| {
        d.marked.clear();
        for r in &d.rows {
            if r.name == ".." { continue; }
            let same = left.iter().any(|(n, dir, size, time)| *n == r.name.to_lowercase() && *dir == r.dir && (r.dir || (size == &r.size && time == &r.time)));
            if !same { d.marked.insert(r.name.clone()); rdiff.push(r.name.clone()); }
        }
    });
    ST.with_borrow(|st| {
        for r in st.rows.iter().filter(|r| !r.hdr) {
            let same = D.with_borrow(|d| d.rows.iter().any(|x| x.name.to_lowercase() == r.name.to_lowercase() && x.dir == r.dir && (r.dir || x.size == r.size)));
            if !same { ldiff.push(crate::exact::row_path(&st.dir, &r.name)); }
        }
    });
    unsafe { select_paths(&ldiff) };
    repaint();
    let msg = tf!("Различаются: слева {}, справа {} (справа помечены, слева выбраны)",
        "Different: {} on the left, {} on the right (marked right, selected left)",
        zh: "两栏不同：左边 {} 项，右边 {} 项（右边已标记，左边已选中）",
        tw: "兩欄不同：左邊 {} 個，右邊 {} 個（右邊已標記，左邊已選取）", ldiff.len(), rdiff.len());
    unsafe { MessageBoxW(h, w(&msg).as_ptr(), w("DNR").as_ptr(), MB_ICONINFORMATION) };
}

pub(crate) fn help(h: HWND) {
    let text = t!(
        "Tab — другая панель · Insert — пометить · F1 помощь · F2 имя · F3 смотр · F4 правка\nF5 копия · F6 перенос · F7 папка · F8 удалить · F9 меню · F10 выход\nAlt+F1/F2 — диск · Alt+F5 — ZIP · Shift+F2 — распаковать в другую панель\nCtrl+U — обменять панели · Ctrl+= — одинаковые · Ctrl+Q — быстрый просмотр\nCtrl+O — панели вкл/выкл · Ctrl+R — обновить · +/- — выбор по маске\nAlt+C — сравнить панели · Alt+J — терминал · Ctrl+Enter — имя в командную строку",
        "Tab switch panel · Insert mark · F1 help · F2 rename · F3 view · F4 edit\nF5 copy · F6 move · F7 mkdir · F8 delete · F9 menu · F10 quit\nAlt+F1/F2 drive · Alt+F5 pack ZIP · Shift+F2 unpack to other panel\nCtrl+U swap · Ctrl+= equal · Ctrl+Q quick view · Ctrl+O panels on/off\nCtrl+R refresh · +/- select by mask · Alt+C compare · Alt+J terminal\nCtrl+Enter puts the name on the command line; type cd or a command below",
        zh: "Tab 切换栏 · Insert 标记 · F1 帮助 · F2 重命名 · F3 查看 · F4 编辑\nF5 复制到对面栏 · F6 移动到对面栏 · F7 新建文件夹 · F8 删除 · F9 菜单 · F10 退出\nAlt+F1/F2 选驱动器 · Alt+F5 打包 ZIP · Shift+F2 解压到对面栏\nCtrl+U 交换两栏 · Ctrl+= 两栏相同 · Ctrl+Q 快速查看 · Ctrl+O 双栏开关\nCtrl+R 刷新 · +/- 按掩码选择 · Alt+C 对比两栏 · Alt+J 终端\nCtrl+Enter 把文件名放进命令栏；下方命令栏可输 cd 或命令回车运行",
        tw: "Tab 切換欄 · Insert 標記 · F1 說明 · F2 重新命名 · F3 檢視 · F4 編輯\nF5 複製到對面欄 · F6 移動到對面欄 · F7 新增資料夾 · F8 刪除 · F9 選單 · F10 結束\nAlt+F1/F2 選磁碟機 · Alt+F5 打包 ZIP · Shift+F2 解壓縮到對面欄\nCtrl+U 交換兩欄 · Ctrl+= 兩欄相同 · Ctrl+Q 快速檢視 · Ctrl+O 雙欄開關\nCtrl+R 重新整理 · +/- 依遮罩選取 · Alt+C 對比兩欄 · Alt+J 終端機\nCtrl+Enter 把檔名放進命令列；下方命令列可輸入 cd 或命令按 Enter 執行");
    unsafe { MessageBoxW(h, w(text).as_ptr(), w("DNR").as_ptr(), MB_ICONINFORMATION) };
}

/// Quick-view lines for the left selection (name, size, date, text head / folder count).
pub(crate) fn quick_lines() -> Vec<String> {
    let Some(p) = selected().2.into_iter().next() else {
        return vec![t!("Ничего не выбрано слева", "Nothing selected on the left", zh: "左边还没选中文件", tw: "左邊還沒選取檔案").into()];
    };
    let mut lines = vec![p.display().to_string()];
    match fs::metadata(&p) {
        Ok(m) => {
            lines.push(format!("{}  ·  {}", if m.is_dir() { "<DIR>".into() } else { size_text(m.len()) }, date_text(m.last_write_time())));
            lines.push(String::new());
            if m.is_dir() {
                let n = fs::read_dir(&p).map(|rd| rd.count()).unwrap_or(0);
                lines.push(format!("{} {}", n, t!("элементов", "items", zh: "项", tw: "個項目")));
            } else {
                use std::io::Read;
                if let Ok(mut f) = fs::File::open(&p) {
                    let mut b = vec![0u8; 8192];
                    let n = f.read(&mut b).unwrap_or(0);
                    b.truncate(n);
                    match view::decode(&b) {
                        Some(s) => lines.extend(s.lines().take(40).map(str::to_string)),
                        None => lines.push(t!("Двоичный файл (F3 — hex)", "Binary file (F3 for hex)", zh: "二进制文件（F3 看十六进制）", tw: "二進位檔案（F3 看十六進位）").into()),
                    }
                }
            }
        }
        Err(e) => lines.push(e.to_string()),
    }
    lines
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
    D.with_borrow_mut(|d| { d.history.push(line.clone()); d.hist_pos = d.history.len(); });
    SetWindowTextW(cmd, w("").as_ptr());
    let right = right_active();
    let dir = if right { right_dir() } else { cur_dir() };
    if let Some(rest) = line.strip_prefix("cd ").or_else(|| (line == "cd..").then_some("..")) {
        let target = rest.trim().trim_matches('"');
        let dest = if target == ".." { dir.parent().map(Path::to_path_buf) }
            else if Path::new(target).is_absolute() { Some(PathBuf::from(target)) }
            else { Some(dir.join(target)) };
        match dest.filter(|p| p.is_dir()) {
            Some(p) if right => set_right(p),
            Some(p) => go(h, p),
            None => warn(h, &not_opened_text(Path::new(target), "")),
        }
        repaint();
        return;
    }
    use std::os::windows::process::CommandExt;
    let spawned = std::process::Command::new(winrust_common::launch::system_program("cmd.exe"))
        .raw_arg("/K").raw_arg(&line).current_dir(if dir.is_dir() { &dir } else { Path::new(r"C:\") }).spawn();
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
    }
}
