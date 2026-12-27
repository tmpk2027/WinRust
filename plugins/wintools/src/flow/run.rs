//! Running a flow: steps in order on a thread of their own, so the window stays alive; a failed step is
//! skipped and reported at the end, and Stop cuts the run short between (and during) steps.
use super::model::{Flow, Kind, Step, parse_keys};
use crate::gui::{HWND, copy_text, w};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::{
    UI::Input::KeyboardAndMouse::*,
    UI::Shell::ShellExecuteW,
    UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL},
};
use winrust_common::{t, tf};

pub(super) static STOP: AtomicBool = AtomicBool::new(false);
static REPORT: Mutex<Option<String>> = Mutex::new(None);

/// Starts `flow`; `done` is posted to `window` when it ends, and `report` then says how it went.
pub(super) fn start(flow: Flow, window: HWND, done: u32) {
    STOP.store(false, Ordering::Relaxed);
    let window = window as isize;
    std::thread::spawn(move || {
        let report = run(&flow);
        if let Ok(mut r) = REPORT.lock() {
            *r = Some(report);
        }
        unsafe { PostMessageW(window as HWND, done, 0, 0) };
    });
}

pub(super) fn report() -> Option<String> {
    REPORT.lock().ok().and_then(|mut r| r.take())
}

fn run(flow: &Flow) -> String {
    let mut failed: Vec<String> = Vec::new();
    let mut done = 0usize;
    for (i, step) in flow.steps.iter().enumerate() {
        if STOP.load(Ordering::Relaxed) {
            break;
        }
        match execute(step) {
            Ok(()) => done += 1,
            Err(e) => {
                let n = i + 1;
                failed.push(tf!("шаг {n}: {e}", "step {n}: {e}", zh: "第 {n} 步：{e}", tw: "第 {n} 步：{e}"));
            }
        }
    }
    let stopped = STOP.load(Ordering::Relaxed) && done + failed.len() < flow.steps.len();
    let head = if stopped {
        tf!("Остановлено после {done} шаг(ов).", "Stopped after {done} step(s).", zh: "已停止，完成了 {done} 步。", tw: "已停止，完成了 {done} 步。")
    } else if failed.is_empty() {
        tf!("Готово: {done} шаг(ов).", "Done: {done} step(s).", zh: "完成，共 {done} 步。", tw: "完成，共 {done} 步。")
    } else {
        let n = failed.len();
        tf!("Готово: {done} шаг(ов), не удалось {n} (пропущены):", "Done: {done} step(s), {n} failed (skipped):", zh: "完成 {done} 步，失败 {n} 步（已跳过）：", tw: "完成 {done} 步，失敗 {n} 步（已略過）：")
    };
    if failed.is_empty() { head } else { format!("{head}\r\n{}", failed.join("\r\n")) }
}

fn execute(step: &Step) -> Result<(), String> {
    match step.kind {
        Kind::Open => {
            let (file, args) = match step.value.split_once(" | ") {
                Some((f, a)) => (f.trim(), Some(a.trim())),
                None => (step.value.trim(), None),
            };
            shell(file, args)
        }
        Kind::Url => {
            let url = step.value.trim();
            let url = if url.contains("://") { url.to_string() } else { format!("https://{url}") };
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return Err(tf!("не веб-адрес: {url}", "not a web address: {url}", zh: "不是网址：{url}", tw: "不是網址：{url}"));
            }
            shell(&url, None)
        }
        Kind::Wait => {
            let ms: u64 = step.value.trim().parse().map_err(|_| {
                let v = &step.value;
                tf!("ожидание не число: {v}", "the wait is not a number: {v}", zh: "等待时间不是数字：{v}", tw: "等待時間不是數字：{v}")
            })?;
            let mut left = ms.min(600_000);
            while left > 0 && !STOP.load(Ordering::Relaxed) {
                let nap = left.min(50);
                std::thread::sleep(std::time::Duration::from_millis(nap));
                left -= nap;
            }
            Ok(())
        }
        Kind::Type => type_text(&step.value),
        Kind::Keys => {
            let vks = parse_keys(&step.value).ok_or_else(|| {
                let v = &step.value;
                tf!("неизвестное сочетание клавиш: {v}", "unknown key combination: {v}", zh: "不认识的按键组合：{v}", tw: "不認識的按鍵組合：{v}")
            })?;
            press(&vks)
        }
        Kind::Copy => {
            copy_text(null_mut(), &step.value);
            Ok(())
        }
    }
}

fn shell(file: &str, args: Option<&str>) -> Result<(), String> {
    if file.is_empty() {
        return Err(t!("нечего открывать", "nothing to open", zh: "没有写要打开什么", tw: "沒有寫要開啟什麼").into());
    }
    let (verb, file_w) = (w("open"), w(file));
    let args_w = args.map(w);
    let code = unsafe {
        ShellExecuteW(null_mut(), verb.as_ptr(), file_w.as_ptr(), args_w.as_ref().map_or(null(), |a| a.as_ptr()), null(), SW_SHOWNORMAL)
    };
    if code as isize > 32 {
        Ok(())
    } else {
        let code = code as isize;
        Err(tf!("не удалось открыть {file} (код {code})", "could not open {file} (code {code})", zh: "打不开 {file}（代码 {code}）", tw: "無法開啟 {file}（代碼 {code}）"))
    }
}

fn input(vk: u16, scan: u16, flags: u32) -> INPUT {
    let mut i: INPUT = unsafe { std::mem::zeroed() };
    i.r#type = INPUT_KEYBOARD;
    i.Anonymous.ki = KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 };
    i
}

fn send(inputs: &[INPUT]) -> Result<(), String> {
    let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(t!("Windows отклонила ввод (окно на переднем плане с правами администратора?)", "Windows refused the simulated input (is the foreground window elevated?)", zh: "Windows 拒绝了模拟输入（前台窗口权限更高？）", tw: "Windows 拒絕了模擬輸入（前景視窗權限更高？）").into())
    }
}

/// Types text as Unicode keystrokes, leaving the clipboard alone.
fn type_text(text: &str) -> Result<(), String> {
    let mut inputs = Vec::new();
    for code in text.encode_utf16() {
        // Enter and Tab as real keys: some windows ignore them as Unicode
        let vk = match code {
            0x0a => 0x0d,
            0x09 => 0x09,
            _ => 0,
        };
        if code == 0x0d {
            continue; // the \n of a CRLF pair presses Enter once
        }
        for up in [0, KEYEVENTF_KEYUP] {
            inputs.push(if vk != 0 { input(vk, 0, up) } else { input(0, code, KEYEVENTF_UNICODE | up) });
        }
        if inputs.len() >= 400 {
            send(&inputs)?;
            inputs.clear();
            if STOP.load(Ordering::Relaxed) {
                return Ok(());
            }
        }
    }
    if inputs.is_empty() { Ok(()) } else { send(&inputs) }
}

fn press(vks: &[u16]) -> Result<(), String> {
    const EXTENDED: [u16; 10] = [0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2d, 0x2e];
    let flags = |vk: u16, up: u32| up | if EXTENDED.contains(&vk) { KEYEVENTF_EXTENDEDKEY } else { 0 };
    let mut inputs: Vec<INPUT> = vks.iter().map(|&vk| input(vk, 0, flags(vk, 0))).collect();
    inputs.extend(vks.iter().rev().map(|&vk| input(vk, 0, flags(vk, KEYEVENTF_KEYUP))));
    send(&inputs)
}
