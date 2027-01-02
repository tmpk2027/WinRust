//! Ending the selected file holder, with one UAC retry.
use crate::locate;
use super::*;

impl App {
    /// Ends the selected holder after confirmation, then asks again.
    pub fn end_selected_owner(&self) {
        let owner = {
            let ui = self.ui.borrow();
            ui.locate.as_ref().and_then(|p| p.owners.get(p.sel).cloned())
        };
        let Some(owner) = owner else { return };
        if !owner.can_end {
            return self.toast(t!("Системный процесс защищён: его нельзя завершить здесь", "A system process is protected: it cannot be ended here", zh: "系统进程受保护，不能在这里结束它", tw: "系統處理程序受到保護，無法在此結束它"));
        }
        let path = owner.path.clone().unwrap_or_default();
        let (name, pid) = (owner.name.clone(), owner.pid);
        let ask = tf!("Завершить «{name}» (PID {pid})?\n{path}\n\nНесохранённые данные в этой программе пропадут.", "End '{name}' (PID {pid})?\n{path}\n\nUnsaved data in this program will be lost.", zh: "结束「{name}」（PID {pid}）？\n{path}\n\n该程序中未保存的数据将丢失。", tw: "結束「{name}」（PID {pid}）？\n{path}\n\n該程式中未儲存的資料將會遺失。");
        if !self.confirm(&ask) {
            return;
        }
        let msg = match locate::end_owner(&owner) {
            Ok(()) | Err(87) => tf!("Завершено: {name} (PID {pid})", "Ended: {name} (PID {pid})", zh: "已结束：{name}（PID {pid}）", tw: "已結束：{name}（PID {pid}）"),
            Err(e) if winrust_common::confirm::may_elevate(winrust_common::confirm::classify(e, self.data.borrow().is_admin), self.data.borrow().is_admin, false) => {
                // one UAC prompt, then the same holder elevated; the
                // re-query below reads back whether the file is free
                let start = owner.born / 10_000_000 - 11_644_473_600;
                let args = vec!["--winrust-admin".into(), "end".into(), format!("{pid}:{start}")];
                match sys::run_elevated_wait(&args) {
                    sys::Elevate::Done(0) => tf!("Завершено: {name} (PID {pid})", "Ended: {name} (PID {pid})", zh: "已结束：{name}（PID {pid}）", tw: "已結束：{name}（PID {pid}）"),
                    sys::Elevate::Cancelled => tf!("已取消管理员确认，{name} (PID {pid}) 没有结束，文件仍被占用", "Administrator prompt cancelled: {name} (PID {pid}) was not ended, the file is still in use", zh: "已取消管理员确认，{name} (PID {pid}) 没有结束，文件仍被占用", tw: "已取消系統管理員確認，{name} (PID {pid}) 沒有結束，檔案仍被佔用"),
                    _ => tf!("{name} (PID {pid})：已用管理员权限重试仍没结束，可能是受保护的系统进程", "{name} (PID {pid}): retried with administrator rights and still not ended - a protected system process", zh: "{name} (PID {pid})：已用管理员权限重试仍没结束，可能是受保护的系统进程", tw: "{name} (PID {pid})：已用系統管理員權限重試仍沒結束，可能是受保護的系統處理程序"),
                }
            }
            Err(5) => tf!("{name} (PID {pid})：受保护的系统进程，即使有管理员权限也不能结束", "{name} (PID {pid}): a protected system process, cannot be ended even with administrator rights", zh: "{name} (PID {pid})：受保护的系统进程，即使有管理员权限也不能结束", tw: "{name} (PID {pid})：受保護的系統處理程序，即使有系統管理員權限也不能結束"),
            Err(_) => tf!("Не удалось завершить: {name} (PID {pid})", "Could not end: {name} (PID {pid})", zh: "无法结束：{name}（PID {pid}）", tw: "無法結束：{name}（PID {pid}）"),
        };
        self.toast(&msg);
        let paths = self.ui.borrow().locate.as_ref().map(|p| p.paths.clone());
        if let Some(paths) = paths {
            self.open_owners(paths);
        }
    }

}
