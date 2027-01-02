//! `wintools ocr [image file]`: offline text recognition of the clipboard image (or the file) with Windows' own
//! OCR engine. The recognized text lands in an editable box; nothing leaves the PC.
mod decode;
mod engine;

use crate::gui::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::Mutex;
use winrust_common::t;

const EDIT: usize = 1;
const STATUS: usize = 2;
const COPY: usize = 3;
const AGAIN: usize = 4; // recognize the clipboard image again
const OPEN: usize = 5; // open an image file
const DONE: u32 = WM_APP + 31;

thread_local! {
    static MAIN_H: Cell<isize> = const { Cell::new(0) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static SOURCE: RefCell<Option<PathBuf>> = const { RefCell::new(None) }; // the file being read; None = clipboard
}
static RESULT: Mutex<Option<Result<engine::Read, String>>> = Mutex::new(None);

pub fn run(file: Option<PathBuf>) {
    let h = window("wintools-ocr", t!("Распознавание текста", "Text recognition (OCR)", zh: "文字识别", tw: "文字辨識"), 640, 480, proc, MAIN, 0);
    SOURCE.set(file);
    start(h);
    crate::gui::run(h, &[]);
}

fn item(id: usize) -> HWND {
    unsafe { GetDlgItem(MAIN_H.get() as HWND, id as i32) }
}

fn status(s: &str) {
    set_text(item(STATUS), s);
}

/// Reads the current source (file or clipboard) and recognizes it on a thread of its own.
fn start(h: HWND) {
    if BUSY.get() {
        return;
    }
    BUSY.set(true);
    for id in [AGAIN, OPEN] {
        unsafe { EnableWindow(item(id), 0) };
    }
    let source = SOURCE.with_borrow(Clone::clone);
    let label = match &source {
        Some(p) => p.display().to_string(),
        None => t!("Картинка из буфера обмена", "Image from the clipboard", zh: "剪贴板里的图片", tw: "剪貼簿裡的圖片").to_string(),
    };
    status(&label);
    set_text(item(EDIT), t!("Распознаю…", "Recognizing…", zh: "正在识别…", tw: "正在辨識…"));
    let window = h as isize;
    std::thread::spawn(move || {
        let image = match &source {
            Some(p) => engine::from_file(p),
            None => engine::from_clipboard(window as HWND),
        };
        let done = image.and_then(|img| engine::recognize(&img));
        if let Ok(mut r) = RESULT.lock() {
            *r = Some(done);
        }
        unsafe { PostMessageW(window as HWND, DONE, 0, 0) };
    });
}

fn done() {
    BUSY.set(false);
    for id in [AGAIN, OPEN] {
        unsafe { EnableWindow(item(id), 1) };
    }
    let Some(done) = RESULT.lock().ok().and_then(|mut r| r.take()) else { return };
    match done {
        Ok(engine::Read { text: Some(text), language }) => {
            set_text(item(EDIT), &text);
            // which language pack read it: the engine follows the user's profile languages
            if language.is_empty() {
                status(t!("Готово. Текст можно править и скопировать.", "Done. The text can be edited and copied.", zh: "完成。文字可以编辑和复制。", tw: "完成。文字可以編輯和複製。"));
            } else {
                status(&winrust_common::tf!("Готово (язык распознавания: {language}). Текст можно править и скопировать.", "Done (recognition language: {language}). The text can be edited and copied.", zh: "完成（识别语言：{language}）。文字可以编辑和复制。", tw: "完成（辨識語言：{language}）。文字可以編輯和複製。"));
            }
        }
        Ok(engine::Read { text: None, .. }) => {
            set_text(item(EDIT), "");
            status(t!("Текст на картинке не найден.", "No text was found in the image.", zh: "图片里没有找到文字。", tw: "圖片裡找不到文字。"));
        }
        Err(e) => {
            set_text(item(EDIT), "");
            status(&e);
        }
    }
}

fn layout(h: HWND) {
    let (cx, cy) = client(h);
    let (gap, bar) = (px(10), px(36));
    place(item(STATUS), gap, gap, cx - 2 * gap, px(20));
    place(item(EDIT), gap, gap + px(24), cx - 2 * gap, cy - bar - gap - px(24) - gap);
    let (bw, y) = (px(150), cy - bar);
    place(item(COPY), gap, y, bw, px(28));
    place(item(AGAIN), gap + bw + gap, y, bw + px(40), px(28));
    place(item(OPEN), gap + 2 * bw + px(40) + 2 * gap, y, bw, px(28));
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            MAIN_H.set(h as isize);
            ctl(h, "STATIC", "", 0, 0, STATUS);
            let e = ctl(h, "EDIT", "", WS_TABSTOP | WS_VSCROLL | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32, WS_EX_CLIENTEDGE, EDIT);
            send(e, EM_SETLIMITTEXT, 0, 0);
            let copy = ctl(h, "BUTTON", t!("Копировать", "Copy", zh: "复制", tw: "複製"), WS_TABSTOP, 0, COPY);
            set_kind(copy, KIND_ACCENT);
            ctl(h, "BUTTON", t!("Распознать из буфера", "Recognize clipboard image", zh: "识别剪贴板图片", tw: "辨識剪貼簿圖片"), WS_TABSTOP, 0, AGAIN);
            ctl(h, "BUTTON", t!("Открыть картинку…", "Open image…", zh: "打开图片…", tw: "開啟圖片…"), WS_TABSTOP, 0, OPEN);
            keep_focus(h);
        }
        WM_SIZE => layout(h),
        DONE => done(),
        WM_COMMAND => match wp & 0xffff {
            COPY => {
                let s = text(item(EDIT));
                if !s.is_empty() {
                    copy_text(h, &s);
                    status(t!("Скопировано.", "Copied.", zh: "已复制。", tw: "已複製。"));
                }
            }
            AGAIN => {
                SOURCE.set(None);
                start(h);
            }
            OPEN => {
                if let Some(p) = open_file(h, "*.png;*.jpg;*.jpeg;*.jfif;*.bmp;*.gif;*.tif;*.tiff;*.webp;*.heic;*.heif;*.avif|*.png;*.jpg;*.jpeg;*.jfif;*.bmp;*.gif;*.tif;*.tiff;*.webp;*.heic;*.heif;*.avif|*.*|*.*|") {
                    SOURCE.set(Some(p));
                    start(h);
                }
            }
            _ => {}
        },
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    0
}
