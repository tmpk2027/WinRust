//! Ending picked processes with one UAC retry (see `end_picked`).
use crate::sys;
use super::*;

impl App {
    /// Ends picked processes: ordinary rights first, identity checked
    /// (PID + start time + image name). Only a rights refusal asks UAC
    /// once and retries exactly those processes elevated, read back
    /// afterwards; cancelling says plainly they were not ended, and a
    /// refusal while already elevated is a protected process, never
    /// "needs administrator rights" again. Returns (ended, message
    /// suffix for the ones that were not).
    pub(super) fn end_picked(&self, targets: &[(u32, u64, String)]) -> (usize, Option<String>) {
        use winrust_common::confirm::{Fail, classify, may_elevate};
        let is_admin = self.data.borrow().is_admin;
        let (mut ok, mut denied, mut protected, mut other) = (0usize, vec![], 0usize, 0usize);
        for (pid, start, name) in targets {
            match sys::end_checked(*pid, *start, Some(name)) {
                Ok(()) => ok += 1,
                Err(e) => match classify(e, is_admin) {
                    Fail::Gone => ok += 1,
                    Fail::NeedAdmin => denied.push((*pid, *start)),
                    Fail::Protected => protected += 1,
                    Fail::Other(_) => other += 1,
                },
            }
        }
        let mut note = None;
        if may_elevate(Fail::NeedAdmin, is_admin, false) && !denied.is_empty() {
            let mut args = vec!["--winrust-admin".to_string(), "end".to_string()];
            args.extend(denied.iter().map(|(pid, start)| format!("{pid}:{start}")));
            match sys::run_elevated_wait(&args) {
                sys::Elevate::Done(_) => {
                    // read back: gone (or PID reused) counts, still
                    // there is a protected process even for an admin
                    for (pid, start) in &denied {
                        match sys::end_checked(*pid, *start, None) {
                            Ok(()) | Err(87) => ok += 1,
                            Err(_) => protected += 1,
                        }
                    }
                }
                sys::Elevate::Cancelled => {
                    note = Some(tf!("已取消管理员确认，{} 个进程没有结束", "Administrator prompt cancelled: {} process(es) were not ended", zh: "已取消管理员确认，{} 个进程没有结束", tw: "已取消系統管理員確認，{} 個處理程序沒有結束", uk: "Запит адміністратора скасовано: {} процес(и) не завершено", denied.len()));
                }
                sys::Elevate::Failed => other += denied.len(),
            }
        }
        if note.is_none() && (protected > 0 || other > 0) {
            note = Some(if protected > 0 {
                tf!("{} 个是受保护的系统进程，即使有管理员权限也不能结束", "{} protected system process(es) cannot be ended even with administrator rights", zh: "{} 个是受保护的系统进程，即使有管理员权限也不能结束", tw: "{} 個是受保護的系統處理程序，即使有系統管理員權限也不能結束", uk: "{} захищених системних процесів не можна завершити навіть із правами адміністратора", protected)
            } else {
                tf!("{} 个未能结束", "{} could not be ended", zh: "{} 个未能结束", tw: "{} 個未能結束", uk: "{} не вдалося завершити", other)
            });
        }
        (ok, note)
    }

    /// The picked identity (PID, start time, image name) of each pid.
    pub(super) fn picked(&self, pids: &[u32]) -> Vec<(u32, u64, String)> {
        let d = self.data.borrow();
        pids.iter().map(|&pid| {
            let p = d.procs.iter().find(|x| x.pid == pid);
            (pid, p.map_or(0, |p| p.start_time), p.map_or(String::new(), |p| p.name.clone()))
        }).collect()
    }

}
