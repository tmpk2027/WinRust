//! `wintools flow`: action flows the user builds — open a program, wait, type, press keys, open a page, copy
//! text — saved to `%APPDATA%\WinRust\flows.txt` and run step by step on a thread of their own.
mod edit;
mod labels;
mod model;
mod run;

use crate::gui::*;
use edit::{add_step, edit_step, move_step};
use labels::{kind_label, kind_short};
use model::{Flow, Kind};
use std::cell::{Cell, RefCell};
use std::sync::atomic::Ordering;
use winrust_common::{t, tf};

const FLOWS: usize = 1;
const STEPS: usize = 2;
const NEW_FLOW: usize = 10;
const RENAME: usize = 11;
const DEL_FLOW: usize = 12;
const ADD0: usize = 20; // one button per step kind, Kind::ALL order
const EDIT_STEP: usize = 30;
const DEL_STEP: usize = 31;
const UP: usize = 32;
const DOWN: usize = 33;
const RUN: usize = 34;
const STOP: usize = 35;
const STATUS: usize = 36;
const DONE: u32 = WM_APP + 33;

thread_local! {
    static MAIN_H: Cell<isize> = const { Cell::new(0) };
    static DATA: RefCell<Vec<Flow>> = const { RefCell::new(Vec::new()) };
    static RUNNING: Cell<bool> = const { Cell::new(false) };
}

pub fn run() {
    let h = window("wintools-flow", t!("Действия", "Action flows", zh: "动作流", tw: "動作流程"), 860, 560, proc, MAIN, 0);
    let flows = model::load().unwrap_or_else(|| {
        vec![model::sample(
            t!("Пример: открыть блокнот и напечатать", "Example: open Notepad and type", zh: "示例：打开记事本并输入文字", tw: "範例：開啟記事本並輸入文字"),
            t!("Привет! Это пример действия.", "Hello! This is an example flow.", zh: "你好！这是一个动作流示例。", tw: "你好！這是一個動作流程範例。"),
        )]
    });
    DATA.set(flows);
    refresh_flows(0);
    status(t!("Выберите действие слева, шаги — справа. Двойной щелчок по действию запускает его.", "Pick a flow on the left; its steps are on the right. Double-click a flow to run it.", zh: "左边选动作流，右边是它的步骤。双击动作流即可运行。", tw: "左邊選動作流程，右邊是它的步驟。雙擊動作流程即可執行。"));
    crate::gui::run(h, &[]);
}

fn item(id: usize) -> HWND {
    unsafe { GetDlgItem(MAIN_H.get() as HWND, id as i32) }
}

fn status(s: &str) {
    set_text(item(STATUS), s);
}

fn sel_flow() -> Option<usize> {
    let i = send(item(FLOWS), LB_GETCURSEL, 0, 0);
    (i >= 0).then_some(i as usize)
}

fn sel_step() -> Option<usize> {
    let i = send(item(STEPS), LB_GETCURSEL, 0, 0);
    (i >= 0).then_some(i as usize)
}

fn refresh_flows(select: usize) {
    let list = item(FLOWS);
    send(list, LB_RESETCONTENT, 0, 0);
    DATA.with_borrow(|flows| {
        for flow in flows {
            send(list, LB_ADDSTRING, 0, w(&flow.name).as_ptr() as isize);
        }
    });
    if DATA.with_borrow(|f| !f.is_empty()) {
        send(list, LB_SETCURSEL, select.min(DATA.with_borrow(|f| f.len() - 1)), 0);
    }
    refresh_steps(0);
}

fn refresh_steps(select: usize) {
    let list = item(STEPS);
    send(list, LB_RESETCONTENT, 0, 0);
    let Some(at) = sel_flow() else { return };
    let count = DATA.with_borrow(|flows| {
        let Some(flow) = flows.get(at) else { return 0 };
        for (i, step) in flow.steps.iter().enumerate() {
            let shown: String = step.value.replace(['\r', '\n'], " ").chars().take(70).collect();
            let n = i + 1;
            let label = kind_label(step.kind);
            send(list, LB_ADDSTRING, 0, w(&tf!("{n}. {label}: {shown}", "{n}. {label}: {shown}", zh: "{n}. {label}：{shown}", tw: "{n}. {label}：{shown}")).as_ptr() as isize);
        }
        flow.steps.len()
    });
    if count > 0 {
        send(list, LB_SETCURSEL, select.min(count - 1), 0);
    }
}

/// Saves after every change; a failure is said in the status line, not hidden.
fn save() {
    if let Err(e) = DATA.with_borrow(|flows| model::save(flows)) {
        let e = e.to_string();
        status(&tf!("Не удалось сохранить действия: {e}", "Could not save the flows: {e}", zh: "无法保存动作流：{e}", tw: "無法儲存動作流程：{e}"));
    }
}

fn start_run(h: HWND) {
    if RUNNING.get() {
        return;
    }
    let Some(flow) = sel_flow().and_then(|at| DATA.with_borrow(|flows| flows.get(at).cloned())) else { return };
    if flow.steps.is_empty() {
        status(t!("В этом действии нет шагов. Добавьте шаг кнопками под списком.", "This flow has no steps. Add one with the buttons under the list.", zh: "这个动作流还没有步骤，用列表下方的按钮添加。", tw: "這個動作流程還沒有步驟，用清單下方的按鈕新增。"));
        return;
    }
    RUNNING.set(true);
    unsafe {
        EnableWindow(item(RUN), 0);
        EnableWindow(item(STOP), 1);
    }
    let name = &flow.name;
    status(&tf!("Выполняю «{name}»…", "Running '{name}'…", zh: "正在运行「{name}」…", tw: "正在執行「{name}」…"));
    run::start(flow, h, DONE);
}

fn layout(h: HWND) {
    let (cx, cy) = client(h);
    let gap = px(10);
    let left = px(220);
    let right_x = gap + left + gap;
    let right_w = (cx - right_x - gap).max(px(200));
    let list_h = (cy - px(210)).max(px(80));
    place(item(FLOWS), gap, gap, left, list_h);
    place(item(STEPS), right_x, gap, right_w, list_h);
    let bw = (left - 2 * gap) / 3;
    for (i, id) in [NEW_FLOW, RENAME, DEL_FLOW].into_iter().enumerate() {
        place(item(id), gap + i as i32 * (bw + gap), gap + list_h + gap, bw, px(28));
    }
    let kw = (right_w - 5 * gap) / 6;
    for i in 0..Kind::ALL.len() {
        place(item(ADD0 + i), right_x + i as i32 * (kw + gap), gap + list_h + gap, kw, px(28));
    }
    let y = gap + list_h + gap + px(38);
    for (i, id) in [EDIT_STEP, DEL_STEP, UP, DOWN].into_iter().enumerate() {
        place(item(id), right_x + i as i32 * (kw + gap), y, kw, px(28));
    }
    place(item(RUN), right_x + 4 * (kw + gap), y, kw, px(28));
    place(item(STOP), right_x + 5 * (kw + gap), y, kw, px(28));
    place(item(STATUS), gap, cy - px(58), cx - 2 * gap, px(50));
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            MAIN_H.set(h as isize);
            for id in [FLOWS, STEPS] {
                ctl(h, "LISTBOX", "", WS_TABSTOP | WS_VSCROLL | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32 | WS_HSCROLL, WS_EX_CLIENTEDGE, id);
            }
            ctl(h, "BUTTON", t!("Новое", "New", zh: "新建", tw: "新增"), WS_TABSTOP, 0, NEW_FLOW);
            ctl(h, "BUTTON", t!("Имя…", "Rename…", zh: "改名…", tw: "改名…"), WS_TABSTOP, 0, RENAME);
            ctl(h, "BUTTON", t!("Удалить", "Delete", zh: "删除", tw: "刪除"), WS_TABSTOP, 0, DEL_FLOW);
            for (i, kind) in Kind::ALL.into_iter().enumerate() {
                let label = kind_short(kind);
                ctl(h, "BUTTON", &format!("+ {label}"), WS_TABSTOP, 0, ADD0 + i);
            }
            ctl(h, "BUTTON", t!("Изменить шаг", "Edit step", zh: "编辑步骤", tw: "編輯步驟"), WS_TABSTOP, 0, EDIT_STEP);
            ctl(h, "BUTTON", t!("Удалить шаг", "Delete step", zh: "删除步骤", tw: "刪除步驟"), WS_TABSTOP, 0, DEL_STEP);
            ctl(h, "BUTTON", t!("Выше", "Move up", zh: "上移", tw: "上移"), WS_TABSTOP, 0, UP);
            ctl(h, "BUTTON", t!("Ниже", "Move down", zh: "下移", tw: "下移"), WS_TABSTOP, 0, DOWN);
            let run_b = ctl(h, "BUTTON", t!("Запустить", "Run", zh: "运行", tw: "執行"), WS_TABSTOP, 0, RUN);
            set_kind(run_b, KIND_ACCENT);
            ctl(h, "BUTTON", t!("Стоп", "Stop", zh: "停止", tw: "停止"), WS_TABSTOP | WS_DISABLED, 0, STOP);
            ctl(h, "STATIC", "", 0, 0, STATUS);
            keep_focus(h);
        }
        WM_SIZE => layout(h),
        DONE => {
            RUNNING.set(false);
            unsafe {
                EnableWindow(item(RUN), 1);
                EnableWindow(item(STOP), 0);
            }
            if let Some(report) = run::report() {
                status(&report);
            }
        }
        WM_COMMAND => {
            let (id, code) = (wp & 0xffff, (wp >> 16) as u32);
            match (id, code) {
                (FLOWS, LBN_SELCHANGE) => refresh_steps(0),
                (FLOWS, LBN_DBLCLK) => start_run(h),
                (STEPS, LBN_DBLCLK) => edit_step(h),
                (NEW_FLOW, _) => {
                    if let Some(name) = prompt(h, t!("Название нового действия", "Name of the new flow", zh: "新动作流的名称", tw: "新動作流程的名稱"), "").filter(|n| !n.trim().is_empty()) {
                        let at = DATA.with_borrow_mut(|flows| {
                            flows.push(Flow { name, steps: Vec::new() });
                            flows.len() - 1
                        });
                        save();
                        refresh_flows(at);
                    }
                }
                (RENAME, _) => {
                    if let Some(at) = sel_flow() {
                        let old = DATA.with_borrow(|flows| flows[at].name.clone());
                        if let Some(name) = prompt(h, t!("Новое название", "New name", zh: "新名称", tw: "新名稱"), &old).filter(|n| !n.trim().is_empty()) {
                            DATA.with_borrow_mut(|flows| flows[at].name = name);
                            save();
                            refresh_flows(at);
                        }
                    }
                }
                (DEL_FLOW, _) => {
                    if let Some(at) = sel_flow() {
                        let name = DATA.with_borrow(|flows| flows[at].name.clone());
                        if confirm(h, &tf!("Удалить действие «{name}»?", "Delete the flow '{name}'?", zh: "删除动作流「{name}」？", tw: "刪除動作流程「{name}」？")) {
                            DATA.with_borrow_mut(|flows| {
                                flows.remove(at);
                            });
                            save();
                            refresh_flows(at.saturating_sub(1));
                        }
                    }
                }
                (EDIT_STEP, _) => edit_step(h),
                (DEL_STEP, _) => {
                    if let (Some(at), Some(i)) = (sel_flow(), sel_step()) {
                        DATA.with_borrow_mut(|flows| {
                            flows[at].steps.remove(i);
                        });
                        save();
                        refresh_steps(i.saturating_sub(1));
                    }
                }
                (UP, _) => move_step(-1),
                (DOWN, _) => move_step(1),
                (RUN, _) => start_run(h),
                (STOP, _) => run::STOP.store(true, Ordering::Relaxed),
                (id, _) if (ADD0..ADD0 + Kind::ALL.len()).contains(&id) => add_step(h, Kind::ALL[id - ADD0]),
                _ => {}
            }
        }
        WM_DESTROY => {
            run::STOP.store(true, Ordering::Relaxed);
            unsafe { PostQuitMessage(0) };
        }
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    0
}
