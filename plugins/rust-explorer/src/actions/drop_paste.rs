use crate::*;
use super::paste::{ShellWork, outcome_done, start_shell_end};

/// A drop's copy/move on a worker: the window stays usable for the whole transfer, however
/// long it takes. False = nothing started (conflict prompt cancelled, no worker).
pub(crate) fn start_drop_paste(h: HWND, cut: bool, paths: &[PathBuf], dir: &PathBuf, clipboard: u32, end: Option<sh::EndOp>) -> bool {
    let Some(paste) = prepare_shell_paste(h, cut, paths, dir) else { if let Some(end) = end { end(false); } return false };
    let (from, to) = (paste.paths.clone(), dir.clone());
    let op = if cut { sh::Op::Move } else { sh::Op::Copy };
    start_shell_end(h, dir.clone(), clipboard, ShellWork::Paste(paste), end, move |owner| outcome_done(sh::fileop(owner as _, op, &from, &to)))
}

/// A drop onto the Recycle Bin on a worker. False = nothing started.
pub(crate) fn start_drop_bin(h: HWND, paths: &[PathBuf], dir: &PathBuf, end: Option<sh::EndOp>) -> bool {
    let Some(asked) = ask_delete::confirm(h, paths) else { if let Some(end) = end { end(false); } return false };
    let Some(p) = jobs::recycle_begin(h as isize) else { if let Some(end) = end { end(false); } return false };
    let slot = std::sync::Arc::new(std::sync::Mutex::new(None));
    let (paths, slot2) = (paths.to_vec(), slot.clone());
    let p2 = p.clone();
    let started = start_shell_end(h, dir.clone(), 0, ShellWork::Bin(slot), end, move |owner| {
        let (done, history, error) = recycle_paths(owner as _, &paths, asked, &p2);
        *slot2.lock().unwrap_or_else(|e| e.into_inner()) = Some((history, error));
        Ok(done)
    });
    if !started { jobs::recycle_abort(&p); }
    started
}

/// Recycle Bin items dropped into a folder, restored on a worker. False = nothing started.
pub(crate) fn start_drop_restore(h: HWND, paths: &[PathBuf], dir: &PathBuf, end: Option<sh::EndOp>) -> bool {
    let (paths, to) = (paths.to_vec(), dir.clone());
    start_shell_end(h, dir.clone(), 0, ShellWork::Items, end, move |_| {
        let failed = paths.iter().filter(|p| recycle::restore_into(p, &to).is_err()).count();
        if failed == 0 { Ok(true) } else { Err(winrust_common::tf!("Не восстановлено: {}", "{} item(s) could not be restored", ja: "{} 件を復元できませんでした", pt: "{} item(ns) não puderam ser restaurados", zh: "{} 个项目无法还原", es: "{} elemento(s) no se pudieron restaurar", de: "{} Element(e) konnten nicht wiederhergestellt werden", fr: "{} élément(s) n’ont pas pu être restaurés", tr: "{} öğe geri yüklenemedi", tw: "{} 個項目無法還原", ko: "{}개 항목을 복원할 수 없습니다", uk: "Не відновлено: {}", failed)) }
    })
}

