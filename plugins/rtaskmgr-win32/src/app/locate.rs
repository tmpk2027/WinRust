//! "Who holds this file" and the window crosshair, in the window: panel
//! state, drop entry, crosshair drag. Queries/frame: `crate::locate`.
use crate::locate::{self, Frame, Owner, Target};
use std::{path::PathBuf, time::Instant};
use winapi::{shared::windef::HWND, um::shellapi::{DragAcceptFiles, DragFinish, DragQueryFileW}};
use super::*;

pub const LOCATE_ROWS: usize = 8;

pub struct LocatePanel {
    pub paths: Vec<PathBuf>,
    pub owners: Vec<Owner>,
    pub sel: usize,
    pub scroll: usize,
    pub loading: bool,
    pub error: Option<u32>,
    pub last_click: Option<(Instant, usize)>,
}

pub struct PickDrag {
    pub frame: Frame,
    pub target: Option<Target>,
}

impl App {
    /// Files may be dropped from Explorer; elevated, so let drops past UIPI.
    pub fn setup_drop(&self, hwnd: HWND) {
        unsafe {
            for h in [Some(hwnd), self.search.handle.hwnd(), self.run_input.handle.hwnd()].into_iter().flatten() {
                DragAcceptFiles(h, 1);
            }
            for msg in [WM_DROPFILES, 0x0049 /* WM_COPYGLOBALDATA */] {
                ChangeWindowMessageFilterEx(hwnd, msg, 1 /* MSGFLT_ALLOW */, std::ptr::null_mut());
            }
        }
    }

    pub fn on_drop_files(&self, hdrop: usize) {
        let hdrop = hdrop as winapi::um::shellapi::HDROP;
        let count = unsafe { DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0) };
        let mut paths = Vec::new();
        for i in 0..count {
            let len = unsafe { DragQueryFileW(hdrop, i, std::ptr::null_mut(), 0) };
            let mut buf = vec![0u16; len as usize + 1];
            let got = unsafe { DragQueryFileW(hdrop, i, buf.as_mut_ptr(), buf.len() as u32) };
            if got > 0 {
                paths.push(PathBuf::from(String::from_utf16_lossy(&buf[..got as usize])));
            }
        }
        unsafe { DragFinish(hdrop) };
        if !paths.is_empty() {
            self.open_owners(paths);
        }
    }

    /// The button beside the drop: pick any file, same panel.
    pub fn pick_owner_file(&self) {
        let Some(path) = self.win.handle.hwnd().and_then(sys::pick_any_file) else { return };
        self.open_owners(vec![PathBuf::from(path)]);
    }

    /// Opens the panel; Restart Manager is asked on a thread, no freeze.
    pub fn open_owners(&self, paths: Vec<PathBuf>) {
        {
            let mut ui = self.ui.borrow_mut();
            ui.run = false;
            ui.tip = None;
            ui.locate = Some(LocatePanel { paths: paths.clone(), owners: vec![], sel: 0, scroll: 0, loading: true, error: None, last_click: None });
        }
        self.search.set_visible(false);
        let n = self.locate_asked.get().wrapping_add(1);
        self.locate_asked.set(n);
        let (tx, hwnd) = (self.locate_read.0.clone(), self.win.handle.hwnd().map_or(0, |h| h as usize));
        let started = std::thread::Builder::new().spawn(move || {
            let _ = tx.send((n, locate::query_many(&paths)));
            unsafe { PostMessageW(hwnd as _, LOCATE_READ, 0, 0) };
        });
        if started.is_err() {
            let mut ui = self.ui.borrow_mut();
            if let Some(p) = &mut ui.locate {
                p.loading = false;
                p.error = Some(8); // ERROR_NOT_ENOUGH_MEMORY: no thread, no query
            }
        }
        self.invalidate();
    }

    pub fn on_locate_read(&self) {
        while let Ok((n, result)) = self.locate_read.1.try_recv() {
            if n != self.locate_asked.get() {
                continue; // a newer drop replaced this question
            }
            let mut ui = self.ui.borrow_mut();
            if let Some(p) = &mut ui.locate {
                p.loading = false;
                match result {
                    Ok(owners) => {
                        p.sel = p.sel.min(owners.len().saturating_sub(1));
                        p.scroll = p.scroll.min(owners.len().saturating_sub(LOCATE_ROWS));
                        p.owners = owners;
                        p.error = None;
                    }
                    Err(e) => p.error = Some(e),
                }
            }
        }
        self.invalidate();
    }

    pub fn close_locate(&self) {
        if self.ui.borrow_mut().locate.take().is_some() {
            if let Some(h) = self.win.handle.hwnd() {
                unsafe { SetFocus(h) };
            }
            self.invalidate();
        }
    }

    pub fn locate_click_row(&self, i: usize) {
        let dbl = {
            let mut ui = self.ui.borrow_mut();
            let Some(p) = &mut ui.locate else { return };
            let now = Instant::now();
            let dbl = p.last_click.is_some_and(|(t, k)| k == i && now.duration_since(t) < std::time::Duration::from_millis(450));
            p.last_click = Some((now, i));
            p.sel = i;
            dbl.then(|| p.owners.get(i).map(|o| o.pid)).flatten()
        };
        if let Some(pid) = dbl {
            self.close_locate();
            self.select_pid(pid, "");
        }
        self.invalidate();
    }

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
        if locate::end_owner(&owner) {
            self.toast(&tf!("Завершено: {name} (PID {pid})", "Ended: {name} (PID {pid})", zh: "已结束：{name}（PID {pid}）", tw: "已結束：{name}（PID {pid}）"));
        } else {
            self.toast(&tf!("Не удалось завершить: {name} (PID {pid})", "Could not end: {name} (PID {pid})", zh: "无法结束：{name}（PID {pid}）", tw: "無法結束：{name}（PID {pid}）"));
        }
        let paths = self.ui.borrow().locate.as_ref().map(|p| p.paths.clone());
        if let Some(paths) = paths {
            self.open_owners(paths);
        }
    }

    pub fn locate_wheel(&self, delta: i16) -> bool {
        let mut ui = self.ui.borrow_mut();
        let Some(p) = &mut ui.locate else { return false };
        let max = p.owners.len().saturating_sub(LOCATE_ROWS);
        p.scroll = if delta > 0 { p.scroll.saturating_sub(1) } else { (p.scroll + 1).min(max) };
        drop(ui);
        self.invalidate();
        true
    }

    /// Keys while the panel is open or the crosshair is dragged.
    pub fn locate_key(&self, vk: u32) -> bool {
        if self.ui.borrow().pick.is_some() {
            if vk as i32 == VK_ESCAPE {
                self.pick_cancel();
            }
            return true;
        }
        if self.ui.borrow().locate.is_none() {
            return false;
        }
        match vk as i32 {
            VK_ESCAPE => self.close_locate(),
            VK_UP | VK_DOWN => {
                let mut ui = self.ui.borrow_mut();
                if let Some(p) = &mut ui.locate {
                    let last = p.owners.len().saturating_sub(1);
                    p.sel = if vk as i32 == VK_UP { p.sel.saturating_sub(1) } else { (p.sel + 1).min(last) };
                    if p.sel < p.scroll {
                        p.scroll = p.sel;
                    } else if p.sel >= p.scroll + LOCATE_ROWS {
                        p.scroll = p.sel + 1 - LOCATE_ROWS;
                    }
                }
                drop(ui);
                self.invalidate();
            }
            VK_RETURN => self.end_selected_owner(),
            _ => {}
        }
        true
    }

    // ================= the window crosshair =================

    /// Pressing the button starts the drag; capture follows over windows.
    pub fn pick_start(&self, hwnd: HWND) {
        let Some(frame) = Frame::new() else {
            return self.toast(t!("Не удалось создать рамку прицела", "Could not create the crosshair frame", zh: "无法创建瞄准框", tw: "無法建立瞄準框"));
        };
        self.ui.borrow_mut().pick = Some(PickDrag { frame, target: None });
        unsafe {
            SetCapture(hwnd);
            SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_CROSS));
        }
        self.toast(t!("Ведите прицел на окно и отпустите кнопку; Esc — отмена", "Drag the crosshair onto a window and release; Esc cancels", zh: "把瞄准器拖到目标窗口上松开；Esc 取消", tw: "把瞄準器拖到目標視窗上放開；Esc 取消"));
    }

    /// True while a crosshair drag is running (the move is ours, not hover).
    pub fn pick_move(&self, hwnd: HWND, x: i32, y: i32) -> bool {
        let mut ui = self.ui.borrow_mut();
        let Some(pick) = &mut ui.pick else { return false };
        let (sx, sy) = self.to_screen(hwnd, x, y);
        pick.target = locate::target_at(sx, sy, hwnd, pick.frame.hwnd());
        match &pick.target {
            Some(t) => pick.frame.show(t.rect, (3.0 * self.scale).round() as i32),
            None => pick.frame.hide(),
        }
        drop(ui);
        unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_CROSS)) };
        true
    }

    /// Release: select the framed window's process. True when a drag ran.
    pub fn pick_finish(&self) -> bool {
        let Some(pick) = self.ui.borrow_mut().pick.take() else { return false };
        unsafe { ReleaseCapture() };
        match pick.target {
            Some(t) => self.select_pid(t.pid, &t.title),
            None => self.toast(t!("Окно не выбрано: ведите прицел на окно другой программы", "No window picked: drag the crosshair onto another program's window", zh: "未选中窗口：请把瞄准器拖到其他程序的窗口上", tw: "未選取視窗：請把瞄準器拖到其他程式的視窗上")),
        }
        self.invalidate();
        true
    }

    pub fn pick_cancel(&self) {
        if self.ui.borrow_mut().pick.take().is_some() {
            unsafe { ReleaseCapture() };
            self.invalidate();
        }
    }

    pub fn pick_capture_lost(&self) {
        self.ui.borrow_mut().pick = None;
    }

    /// Highlights one process: Details page, row selected, scrolled to.
    pub fn select_pid(&self, pid: u32, title: &str) {
        if !self.ui.borrow().search.is_empty() {
            self.search.set_text("");
            self.ui.borrow_mut().search.clear();
            self.rebuild();
        }
        self.go_details(&[pid]);
        let name = self.data.borrow().procs.iter().find(|p| p.pid == pid).map(|p| p.name.clone());
        match name {
            Some(name) if title.is_empty() => {
                self.toast(&tf!("Выбрано: {name} (PID {pid})", "Selected: {name} (PID {pid})", zh: "已选中：{name}（PID {pid}）", tw: "已選取：{name}（PID {pid}）"));
            }
            Some(name) => {
                self.toast(&tf!("Выбрано: {name} (PID {pid}) — {title}", "Selected: {name} (PID {pid}) - {title}", zh: "已选中：{name}（PID {pid}）——{title}", tw: "已選取：{name}（PID {pid}）——{title}"));
            }
            None => {
                self.toast(&tf!("Процесс PID {pid} уже завершён или не виден в списке", "Process PID {pid} has already ended or is not in the list", zh: "进程 PID {pid} 已结束或不在列表中", tw: "處理程序 PID {pid} 已結束或不在清單中"));
            }
        }
        self.invalidate();
    }

    /// The panel's place: centred in the body, as tall as its rows need.
    pub fn locate_layout(&self, lay: &mut Lay, ui: &Ui, body: R) {
        let Some(p) = &ui.locate else { return };
        let px = |v: f64| (v * self.scale).round() as i32;
        let rows = p.owners.len().clamp(1, LOCATE_ROWS) as i32;
        let w = px(760.0).min(body.w() - px(40.0));
        let h = px(104.0) + rows * px(52.0) + px(64.0);
        let x = body.l + (body.w() - w) / 2;
        let y = body.t + ((body.h() - h) / 2).max(px(12.0));
        lay.locate_panel = R::new(x, y, x + w, y + h);
        lay.locate_rows = (0..rows as usize)
            .map(|i| R::new(x + px(16.0), y + px(104.0) + i as i32 * px(52.0), x + w - px(16.0), y + px(104.0) + (i as i32 + 1) * px(52.0)))
            .collect();
        let (bt, bb) = (y + h - px(52.0), y + h - px(16.0));
        lay.locate_close = R::new(x + w - px(16.0) - px(110.0), bt, x + w - px(16.0), bb);
        lay.locate_end = R::new(lay.locate_close.l - px(12.0) - px(190.0), bt, lay.locate_close.l - px(12.0), bb);
    }
}
