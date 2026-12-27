//! `wintools translate [text…]`: a translation window. The source language is guessed from the script; the
//! translation itself is done by a free online service (MyMemory), and the window says the text goes there.
mod api;

use crate::gui::*;
use std::cell::Cell;
use std::sync::Mutex;
use winrust_common::t;

const INPUT: usize = 1;
const TARGET: usize = 2;
const GO: usize = 3;
const OUTPUT: usize = 4;
const COPY: usize = 5;
const NOTE: usize = 6;
const DONE: u32 = WM_APP + 32;

thread_local! {
    static MAIN_H: Cell<isize> = const { Cell::new(0) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
}
static RESULT: Mutex<Option<Result<String, String>>> = Mutex::new(None);

pub fn run(text: String) {
    let h = window("wintools-translate", t!("Переводчик", "Translator", zh: "翻译", tw: "翻譯"), 640, 520, proc, MAIN, 0);
    let initial = if text.trim().is_empty() { clipboard_text(h).unwrap_or_default() } else { text };
    set_text(item(INPUT), &initial.replace("\r\n", "\n").replace('\n', "\r\n"));
    crate::gui::run(h, &[]);
}

fn item(id: usize) -> HWND {
    unsafe { GetDlgItem(MAIN_H.get() as HWND, id as i32) }
}

fn note(s: &str) {
    set_text(item(NOTE), s);
}

fn go(h: HWND) {
    if BUSY.get() {
        return;
    }
    let text = text(item(INPUT));
    if text.trim().is_empty() {
        note(t!("Введите или вставьте текст.", "Type or paste some text first.", zh: "请先输入或粘贴文本。", tw: "請先輸入或貼上文字。"));
        return;
    }
    let at = send(item(TARGET), CB_GETCURSEL, 0, 0).max(0) as usize;
    let target = api::TARGETS[at.min(api::TARGETS.len() - 1)].0;
    BUSY.set(true);
    unsafe { EnableWindow(item(GO), 0) };
    note(t!("Перевожу…", "Translating…", zh: "正在翻译…", tw: "正在翻譯…"));
    let window = h as isize;
    std::thread::spawn(move || {
        let done = api::translate(&text, target);
        if let Ok(mut r) = RESULT.lock() {
            *r = Some(done);
        }
        unsafe { PostMessageW(window as HWND, DONE, 0, 0) };
    });
}

fn done() {
    BUSY.set(false);
    unsafe { EnableWindow(item(GO), 1) };
    let Some(done) = RESULT.lock().ok().and_then(|mut r| r.take()) else { return };
    match done {
        Ok(text) => {
            set_text(item(OUTPUT), &text);
            note(t!("Готово.", "Done.", zh: "完成。", tw: "完成。"));
        }
        Err(e) => note(&e),
    }
}

fn layout(h: HWND) {
    let (cx, cy) = client(h);
    let gap = px(10);
    let half = (cy - px(120)) / 2;
    place(item(INPUT), gap, gap, cx - 2 * gap, half);
    let mid = gap + half + gap;
    place(item(TARGET), gap, mid, px(180), px(240)); // the list drops down over the result box
    place(item(GO), gap + px(190), mid, px(140), px(28));
    place(item(COPY), gap + px(340), mid, px(120), px(28));
    place(item(OUTPUT), gap, mid + px(38), cx - 2 * gap, half - px(38));
    place(item(NOTE), gap, cy - px(44), cx - 2 * gap, px(36));
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            MAIN_H.set(h as isize);
            for (id, readonly) in [(INPUT, 0), (OUTPUT, ES_READONLY)] {
                let e = ctl(h, "EDIT", "", WS_TABSTOP | WS_VSCROLL | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | readonly) as u32, WS_EX_CLIENTEDGE, id);
                send(e, EM_SETLIMITTEXT, 0, 0);
            }
            let combo = ctl(h, "COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32, 0, TARGET);
            for (_, label) in api::TARGETS {
                send(combo, CB_ADDSTRING, 0, w(label).as_ptr() as isize);
            }
            // Chinese by default, English when the interface is Chinese: the pair this tool is usually opened for
            let chinese = matches!(winrust_common::lang!(), winrust_common::Lang::Zh | winrust_common::Lang::ZhTw);
            send(combo, CB_SETCURSEL, if chinese { 2 } else { 0 }, 0);
            let go = ctl(h, "BUTTON", t!("Перевести", "Translate", zh: "翻译", tw: "翻譯"), WS_TABSTOP, 0, GO);
            set_kind(go, KIND_ACCENT);
            ctl(h, "BUTTON", t!("Копировать", "Copy", zh: "复制", tw: "複製"), WS_TABSTOP, 0, COPY);
            ctl(h, "STATIC", t!("Перевод делает бесплатная онлайн-служба MyMemory: текст отправляется на api.mymemory.translated.net. Язык исходного текста определяется по алфавиту.", "Translation is done by the free online MyMemory service: the text is sent to api.mymemory.translated.net. The source language is guessed from its script.", zh: "翻译由免费在线服务 MyMemory 完成：文本会发送到 api.mymemory.translated.net。源语言按文字系统自动判断。", tw: "翻譯由免費線上服務 MyMemory 完成：文字會傳送到 api.mymemory.translated.net。來源語言依文字系統自動判斷。"), 0, 0, NOTE);
            keep_focus(h);
        }
        WM_SIZE => layout(h),
        DONE => done(),
        WM_COMMAND => match wp & 0xffff {
            GO => go(h),
            COPY => {
                let s = text(item(OUTPUT));
                if !s.is_empty() {
                    copy_text(h, &s);
                    note(t!("Скопировано.", "Copied.", zh: "已复制。", tw: "已複製。"));
                }
            }
            _ => {}
        },
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    0
}
