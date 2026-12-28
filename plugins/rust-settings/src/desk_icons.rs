//! Desktop icon options on the Personalization page: size, label size, spacing, tile style,
//! label lines and the shortcut arrow. The values live in the same %APPDATA%\WinRust value
//! files the desktop (rust-explorer --desktop) reads; after writing, a registered broadcast
//! makes the desktop re-read and redraw at once.

use crate::*;
use std::path::PathBuf;

pub(crate) const SIZES: [u32; 7] = [60, 75, 85, 100, 115, 125, 150];
pub(crate) const LABEL_SIZES: [u32; 6] = [70, 85, 100, 115, 125, 150];
pub(crate) const SPACINGS: [u32; 4] = [85, 100, 115, 130];
pub(crate) const LABEL_LINES: [u32; 3] = [1, 2, 3];

fn file(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"WinRust").join(name)
}

fn read_num(name: &str, allowed: &[u32], fallback: u32) -> u32 {
    std::fs::read_to_string(file(name)).ok().and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|v| allowed.contains(v)).unwrap_or(fallback)
}

fn write_num(name: &str, value: u32) {
    let k = file(name);
    if let Some(parent) = k.parent() { let _ = std::fs::create_dir_all(parent); }
    let _ = winrust_common::style::write_atomic_bytes(&k, value.to_string().as_bytes());
    broadcast();
}

fn broadcast() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, PostMessageW, RegisterWindowMessageW};
    let name: Vec<u16> = "WinRustDeskIconsChanged\0".encode_utf16().collect();
    unsafe {
        let msg = RegisterWindowMessageW(name.as_ptr());
        if msg != 0 { PostMessageW(HWND_BROADCAST, msg, 0, 0); }
    }
}

/// Rows of the "Desktop icons" group, ids: 0 size, 1 label size, 2 spacing, 3 style, 4 lines, 5 arrow.
pub(crate) fn rows() -> Vec<Row> {
    vec![
        Row::Header(t!("Значки рабочего стола", "Desktop icons", zh: "桌面图标", tw: "桌面圖示").into()),
        Row::Cycle(t!("Размер значков рабочего стола", "Desktop icon size", zh: "桌面图标大小", tw: "桌面圖示大小").into(), size_text, Op::DeskIcon(0)),
        Row::Cycle(t!("Размер подписей значков", "Icon label size", zh: "图标文字大小", tw: "圖示文字大小").into(), label_text, Op::DeskIcon(1)),
        Row::Cycle(t!("Интервал между значками", "Desktop icon spacing", zh: "桌面图标间距", tw: "桌面圖示間距").into(), spacing_text, Op::DeskIcon(2)),
        Row::Cycle(t!("Стиль значков рабочего стола", "Desktop icon style", zh: "桌面图标样式", tw: "桌面圖示樣式").into(), style_text, Op::DeskIcon(3)),
        Row::Cycle(t!("Строк в подписи значка", "Icon label lines", zh: "图标文字行数", tw: "圖示文字行數").into(), lines_text, Op::DeskIcon(4)),
        Row::Cycle(t!("Стрелка ярлыка", "Shortcut arrow", zh: "快捷方式箭头", tw: "捷徑箭頭").into(), arrow_text, Op::DeskIcon(5)),
        Row::Cycle(t!("Умная группировка рабочего стола", "Desktop smart grouping", zh: "桌面智能分组", tw: "桌面智慧分組").into(), groups_text, Op::DeskIcon(6)),
    ]
}

fn pct(v: u32) -> String { format!("{v}%") }
pub(crate) fn size_text() -> String { pct(read_num("desktop-scale.txt", &SIZES, 100)) }
pub(crate) fn label_text() -> String { pct(read_num("desktop-label-size.txt", &LABEL_SIZES, 100)) }
pub(crate) fn spacing_text() -> String { pct(read_num("desktop-spacing.txt", &SPACINGS, 100)) }
pub(crate) fn lines_text() -> String { read_num("desktop-label-lines.txt", &LABEL_LINES, 2).to_string() }

fn style_names() -> Vec<String> {
    vec![
        t!("Классический", "Classic", zh: "经典", tw: "經典").into(),
        t!("Стеклянный", "Glass", zh: "玻璃", tw: "玻璃").into(),
        t!("Минимальный", "Minimal", zh: "极简", tw: "極簡").into(),
    ]
}

pub(crate) fn style_text() -> String {
    style_names().into_iter().nth(read_num("desktop-icon-style.txt", &[0, 1, 2], 0) as usize).unwrap_or_default()
}

fn arrow_shown() -> bool {
    std::fs::read_to_string(file("desktop-arrow.txt")).map_or(true, |s| s.trim() != "0")
}

pub(crate) fn arrow_text() -> String {
    if arrow_shown() {
        t!("Показана", "Shown", zh: "显示", tw: "顯示").into()
    } else {
        t!("Скрыта", "Hidden", zh: "隐藏", tw: "隱藏").into()
    }
}

pub(crate) fn choices(id: u8) -> (Vec<String>, Option<usize>) {
    let pcts = |v: &[u32], cur: u32| (v.iter().map(|&n| pct(n)).collect::<Vec<_>>(), v.iter().position(|&n| n == cur));
    match id {
        0 => pcts(&SIZES, read_num("desktop-scale.txt", &SIZES, 100)),
        1 => pcts(&LABEL_SIZES, read_num("desktop-label-size.txt", &LABEL_SIZES, 100)),
        2 => pcts(&SPACINGS, read_num("desktop-spacing.txt", &SPACINGS, 100)),
        3 => (style_names(), Some(read_num("desktop-icon-style.txt", &[0, 1, 2], 0) as usize)),
        4 => (LABEL_LINES.iter().map(|n| n.to_string()).collect(), LABEL_LINES.iter().position(|&n| n == read_num("desktop-label-lines.txt", &LABEL_LINES, 2))),
        5 => (vec![arrow_text_on(), arrow_text_off()], Some(if arrow_shown() { 0 } else { 1 })),
        _ => (vec![t!("Включена", "On", zh: "开", tw: "開").into(), t!("Выключена", "Off", zh: "关", tw: "關").into()], Some(if groups_on() { 0 } else { 1 })),
    }
}

fn arrow_text_on() -> String { t!("Показана", "Shown", zh: "显示", tw: "顯示").into() }
fn arrow_text_off() -> String { t!("Скрыта", "Hidden", zh: "隐藏", tw: "隱藏").into() }

pub(crate) fn choose(id: u8, i: usize) {
    match id {
        0 => if let Some(&v) = SIZES.get(i) { write_num("desktop-scale.txt", v); },
        1 => if let Some(&v) = LABEL_SIZES.get(i) { write_num("desktop-label-size.txt", v); },
        2 => if let Some(&v) = SPACINGS.get(i) { write_num("desktop-spacing.txt", v); },
        3 => write_num("desktop-icon-style.txt", i.min(2) as u32),
        4 => if let Some(&v) = LABEL_LINES.get(i) { write_num("desktop-label-lines.txt", v); },
        5 => write_num("desktop-arrow.txt", if i == 0 { 1 } else { 0 }),
        _ => set_groups_on(i == 0),
    }
}

fn groups_on() -> bool {
    std::fs::read_to_string(file("desktop-groups.txt")).is_ok_and(|s| s.lines().any(|l| l == "enabled\t1"))
}
pub(crate) fn groups_text() -> String {
    if groups_on() { t!("Включена", "On", zh: "开", tw: "開").into() } else { t!("Выключена", "Off", zh: "关", tw: "關").into() }
}
fn set_groups_on(on: bool) {
    let k = file("desktop-groups.txt");
    let old = std::fs::read_to_string(&k).unwrap_or_default();
    let mut lines: Vec<String> = old.lines().filter(|l| !l.starts_with("enabled\t")).map(str::to_string).collect();
    lines.insert(0, format!("enabled\t{}", u8::from(on)));
    if let Some(parent) = k.parent() { let _ = std::fs::create_dir_all(parent); }
    let _ = winrust_common::style::write_atomic_bytes(&k, (lines.join("\n") + "\n").as_bytes());
    broadcast();
}
