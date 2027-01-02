//! Desktop organization workbench (DeskBox-inspired, own implementation): preview
//! rule-based routing of loose desktop files into real folders under Documents,
//! apply only after confirmation, and undo the last batch. Shortcuts, folders and
//! the public desktop are never touched; a file still being written is left alone.

use super::*;
use std::collections::BTreeMap;
use std::io::Write as _;
use std::time::{Duration, SystemTime};

const SETTLE: Duration = Duration::from_secs(30);
const SKIP_EXTS: &[&str] = &["lnk", "url", "exe", "msi", "appref-ms", "com", "scr"];

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Move {
    pub src: PathBuf,
    pub dst: PathBuf,
    pub group: String,
}

pub(crate) fn history_file() -> PathBuf { icons_marker().with_file_name("desktop-organize-history.txt") }

pub(crate) fn organizer_root() -> Option<PathBuf> {
    sh::known_dir(&windows::Win32::UI::Shell::FOLDERID_Documents)
        .map(|d| d.join("WinRust Desktop Organizer"))
}

fn safe_folder(name: &str) -> String {
    let s: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let s = s.trim().trim_end_matches('.').to_string();
    if s.is_empty() { "Other".into() } else { s }
}

/// First free destination: `name.ext`, then `name (2).ext`, ... Pure given `exists`.
fn unique_dst(dir: &Path, name: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let first = dir.join(name);
    if !exists(&first) { return first; }
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| name.into());
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|c| !exists(c)).unwrap()
}

/// Whether a desktop entry may be routed: a settled regular file, not a shortcut
/// or program, not hidden/system, not desktop.ini. Pure.
fn routable(name: &str, is_file: bool, attrs: u32, age: Option<Duration>) -> bool {
    if !is_file || name.eq_ignore_ascii_case("desktop.ini") { return false; }
    if attrs & 0x2 != 0 || attrs & 0x4 != 0 { return false; } // hidden / system
    let ext = Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if SKIP_EXTS.contains(&ext.as_str()) { return false; }
    age.is_none_or(|a| a >= SETTLE)
}

/// Build the routing plan for the user's own desktop (never the public one).
/// Returns the moves plus how many files were skipped as not yet settled.
pub(crate) fn plan() -> Option<(Vec<Move>, usize)> {
    let desktop = sh::desktop_dirs().into_iter().next()?;
    let root = organizer_root()?;
    let cfg = groups::load_cfg();
    let defs = groups::all_defs(&cfg);
    let skip_groups: Vec<&str> = defs.iter().filter(|d| !d.custom && !d.partition).take(2).chain(defs.iter().filter(|d| d.partition)).map(|d| d.name.as_str()).collect();
    let mut moves = Vec::new();
    let mut unsettled = 0usize;
    let mut taken: Vec<PathBuf> = Vec::new();
    let mut entries: Vec<_> = fs::read_dir(&desktop).ok()?.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(md) = e.metadata() else { continue };
        let age = md.modified().ok().and_then(|m| SystemTime::now().duration_since(m).ok());
        if !routable(&name, md.is_file(), md.file_attributes(), age) {
            if md.is_file() && age.is_some_and(|a| a < SETTLE) { unsettled += 1; }
            continue;
        }
        if super::partition::is_loose(&cfg, &name) { continue; } // scattered by hand: never auto-archived
        let g = groups::classify(&name, false, &defs, &cfg.manual);
        let group = defs[g].name.clone();
        if skip_groups.contains(&group.as_str()) { continue; }
        let dir = root.join(safe_folder(&group));
        let dst = unique_dst(&dir, &name, |p| p.exists() || taken.contains(&p.to_path_buf()));
        taken.push(dst.clone());
        moves.push(Move { src: e.path(), dst, group });
    }
    Some((moves, unsettled))
}

/// Move one file copy-first: rename when possible, else copy, verify the size,
/// then remove the source. On any failure the source stays put.
fn move_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    if let Some(parent) = dst.parent() { fs::create_dir_all(parent)?; }
    if fs::rename(src, dst).is_ok() { return Ok(()); }
    let copied = fs::copy(src, dst)?;
    let want = fs::metadata(src)?.len();
    if copied != want || fs::metadata(dst).map(|m| m.len()).unwrap_or(0) != want {
        let _ = fs::remove_file(dst);
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "copy size mismatch"));
    }
    if let Err(e) = fs::remove_file(src) {
        let _ = fs::remove_file(dst);
        return Err(e);
    }
    Ok(())
}

fn record_batch(done: &[Move]) {
    if done.is_empty() { return; }
    if let Some(parent) = history_file().parent() { let _ = fs::create_dir_all(parent); }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(history_file()) {
        let _ = writeln!(f, "batch\t{}", done.len());
        for m in done { let _ = writeln!(f, "move\t{}\t{}", m.dst.display(), m.src.display()); }
    }
}

/// The last recorded batch, oldest first. Pure over the history text.
fn last_batch(text: &str) -> Vec<(PathBuf, PathBuf)> {
    let mut batches: Vec<Vec<(PathBuf, PathBuf)>> = Vec::new();
    for line in text.lines() {
        let mut p = line.splitn(3, '\t');
        match (p.next(), p.next(), p.next()) {
            (Some("batch"), _, _) => batches.push(Vec::new()),
            (Some("move"), Some(dst), Some(src)) => {
                if let Some(b) = batches.last_mut() { b.push((PathBuf::from(dst), PathBuf::from(src))); }
            }
            _ => {}
        }
    }
    batches.pop().unwrap_or_default()
}

pub(crate) fn has_history() -> bool {
    fs::read_to_string(history_file()).map(|t| !last_batch(&t).is_empty()).unwrap_or(false)
}

fn say(h: HWND, text: &str) {
    unsafe { MessageBoxW(h, w(text).as_ptr(), w("WinRust").as_ptr(), MB_ICONINFORMATION | MB_SETFOREGROUND) };
}

/// Preview dialog: counts and examples per group, destination, what is untouched.
/// Nothing moves until the user picks Apply.
pub(crate) fn preview_and_apply(h: HWND) {
    let Some((moves, unsettled)) = plan() else {
        return say(h, t!("Не удалось прочитать рабочий стол или папку документов.", "Could not read the desktop or the Documents folder.", zh: "读不到桌面或文档文件夹，整理没有进行。", tw: "讀不到桌面或文件資料夾，整理沒有進行。"));
    };
    if moves.is_empty() {
        return say(h, t!("На рабочем столе нет файлов для сортировки. Ярлыки и папки не трогаем.", "No loose files to organize on the desktop. Shortcuts and folders are left alone.", zh: "桌面上没有可整理的散文件。快捷方式和文件夹不会动。", tw: "桌面上沒有可整理的散檔案。捷徑和資料夾不會動。"));
    }
    let mut by_group: BTreeMap<&str, Vec<&Move>> = BTreeMap::new();
    for m in &moves { by_group.entry(&m.group).or_default().push(m); }
    let mut body = String::new();
    for (group, items) in &by_group {
        body += &format!("{group}: {}\n", items.len());
        for m in items.iter().take(3) {
            body += &format!("  {}\n", m.src.file_name().unwrap_or_default().to_string_lossy());
        }
        if items.len() > 3 { body += "  …\n"; }
    }
    let n = moves.len();
    let root = organizer_root().map(|r| r.display().to_string()).unwrap_or_default();
    body += &tf!("Всего: {n}. Папка назначения: {root}\nЯрлыки, папки и общий рабочий стол не трогаем. Последнюю сортировку можно отменить.",
        "Total: {n}. Destination: {root}\nShortcuts, folders and the public desktop are untouched. The last organization can be undone.",
        zh: "共 {n} 个。归档到：{root}\n快捷方式、文件夹和公共桌面不会动。整理后可以撤销上一次。",
        tw: "共 {n} 個。歸檔到：{root}\n捷徑、資料夾和公用桌面不會動。整理後可以復原上一次。");
    if unsettled > 0 {
        body += &tf!("\nПропущено недавно изменённых (ещё записываются): {unsettled}", "\nSkipped recently changed (still being written): {unsettled}", zh: "\n刚改动、可能还在写入的已跳过：{unsettled} 个", tw: "\n剛改動、可能還在寫入的已跳過：{unsettled} 個");
    }
    let apply = t!("Сортировать", "Organize", zh: "开始整理", tw: "開始整理");
    let heading = t!("Предпросмотр сортировки рабочего стола", "Desktop organization preview", zh: "桌面整理预览", tw: "桌面整理預覽");
    match crate::task_dialog::choose(h, "WinRust", heading, &body, &[apply], None, None) {
        Ok((id, _)) if id == crate::task_dialog::FIRST_ID => {}
        _ => return,
    }
    let (mut done, mut failed) = (Vec::new(), 0usize);
    for m in &moves {
        match move_file(&m.src, &m.dst) {
            Ok(()) => done.push(m.clone()),
            Err(_) => failed += 1,
        }
    }
    record_batch(&done);
    reload(h);
    let n = done.len();
    let mut msg = tf!("Готово: перемещено {n}.", "Done: moved {n}.", zh: "整理完成：已归档 {n} 个。", tw: "整理完成：已歸檔 {n} 個。");
    if failed > 0 {
        msg += &tf!(" Не удалось: {failed} (остались на месте).", " Failed: {failed} (left in place).", zh: " 失败 {failed} 个（留在原地没动）。", tw: " 失敗 {failed} 個（留在原地沒動）。");
    }
    say(h, &msg);
}

/// Undo the last organization batch: move everything back, never overwriting.
pub(crate) fn undo_last(h: HWND) {
    let text = fs::read_to_string(history_file()).unwrap_or_default();
    let batch = last_batch(&text);
    if batch.is_empty() {
        return say(h, t!("Нечего отменять.", "Nothing to undo.", zh: "没有可撤销的整理。", tw: "沒有可復原的整理。"));
    }
    let n = batch.len();
    let body = tf!("Вернуть {n} файл(ов) на рабочий стол? Существующие файлы не перезаписываем.", "Move {n} file(s) back to the desktop? Existing files are never overwritten.", zh: "把上次整理的 {n} 个文件移回桌面？同名文件不会覆盖。", tw: "把上次整理的 {n} 個檔案移回桌面？同名檔案不會覆寫。");
    let yes = t!("Вернуть", "Move back", zh: "移回桌面", tw: "移回桌面");
    let heading = t!("Отменить сортировку", "Undo organization", zh: "撤销上次整理", tw: "復原上次整理");
    match crate::task_dialog::choose(h, "WinRust", heading, &body, &[yes], None, None) {
        Ok((id, _)) if id == crate::task_dialog::FIRST_ID => {}
        _ => return,
    }
    let (mut back, mut stuck) = (0usize, Vec::new());
    for (dst, src) in &batch {
        let target = unique_dst(src.parent().unwrap_or(Path::new(".")), &src.file_name().unwrap_or_default().to_string_lossy(), |p| p.exists());
        match move_file(dst, &target) {
            Ok(()) => back += 1,
            Err(_) => stuck.push(Move { src: target, dst: dst.clone(), group: String::new() }),
        }
    }
    // Rewrite history without the undone batch; keep only what could not go back.
    let mut lines: Vec<&str> = text.lines().collect();
    if let Some(pos) = lines.iter().rposition(|l| l.starts_with("batch\t")) { lines.truncate(pos); }
    let mut kept = lines.join("\n");
    if !kept.is_empty() { kept.push('\n'); }
    let _ = winrust_common::style::write_atomic_bytes(&history_file(), kept.as_bytes());
    record_batch(&stuck);
    reload(h);
    let mut msg = tf!("Возвращено: {back}.", "Moved back: {back}.", zh: "已移回 {back} 个。", tw: "已移回 {back} 個。");
    if !stuck.is_empty() {
        let failed = stuck.len();
        msg += &tf!(" Не удалось: {failed}.", " Failed: {failed}.", zh: " 失败 {failed} 个，还留在归档文件夹。", tw: " 失敗 {failed} 個，還留在歸檔資料夾。");
    }
    say(h, &msg);
}

pub(crate) fn open_root() {
    if let Some(root) = organizer_root() {
        let _ = fs::create_dir_all(&root);
        // Our own file manager, not explorer.exe: the native window only flashed open before being handed over.
        // No native-Explorer fallback: that window popping up is the bug, not a fallback.
        if let Ok(e) = std::env::current_exe() { let _ = std::process::Command::new(e).arg(&root).spawn(); }
    }
}

/// DeskBox-style auto-archive, off by default (desktop right-click View toggle):
/// every minute or so, settled loose files are routed exactly like the manual
/// preview would, on a background thread, and recorded as a batch so the usual
/// "undo last organization" brings them back. Unsettled files wait for a later
/// pass; the desktop watcher refreshes the icons after the moves.
pub(crate) fn auto_tick() {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    static BUSY: AtomicBool = AtomicBool::new(false);
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if now.saturating_sub(LAST.load(Ordering::Relaxed)) < 60 || BUSY.swap(true, Ordering::Relaxed) { return; }
    LAST.store(now, Ordering::Relaxed);
    std::thread::spawn(move || {
        if groups::load_cfg().auto_organize {
            if let Some((moves, _)) = plan() {
                let done: Vec<Move> = moves.iter().filter(|m| move_file(&m.src, &m.dst).is_ok()).cloned().collect();
                record_batch(&done);
            }
        }
        BUSY.store(false, Ordering::Relaxed);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routable_skips_shortcuts_hidden_and_unsettled() {
        assert!(routable("report.pdf", true, 0, Some(Duration::from_secs(3600))));
        assert!(!routable("WeChat.lnk", true, 0, Some(Duration::from_secs(3600))));
        assert!(!routable("desktop.ini", true, 0, Some(Duration::from_secs(3600))));
        assert!(!routable("secret.txt", true, 0x2, Some(Duration::from_secs(3600))));
        assert!(!routable("downloading.zip", true, 0, Some(Duration::from_secs(3))));
        assert!(!routable("Folder", false, 0, Some(Duration::from_secs(3600))));
    }

    #[test]
    fn unique_dst_numbers_collisions() {
        let dir = Path::new("C:\\dest");
        let taken = [dir.join("a.txt"), dir.join("a (2).txt")];
        assert_eq!(unique_dst(dir, "a.txt", |p| taken.contains(&p.to_path_buf())), dir.join("a (3).txt"));
        assert_eq!(unique_dst(dir, "b.txt", |_| false), dir.join("b.txt"));
    }

    #[test]
    fn last_batch_reads_only_the_newest() {
        let text = "batch\t1\nmove\tD:\\a.txt\tC:\\Desktop\\a.txt\nbatch\t2\nmove\tD:\\b.txt\tC:\\Desktop\\b.txt\nmove\tD:\\c.txt\tC:\\Desktop\\c.txt\n";
        let b = last_batch(text);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].1, PathBuf::from("C:\\Desktop\\b.txt"));
        assert!(last_batch("").is_empty());
    }

    #[test]
    fn safe_folder_strips_path_chars() {
        assert_eq!(safe_folder("a/b:c"), "a_b_c");
        assert_eq!(safe_folder("  "), "Other");
    }
}
