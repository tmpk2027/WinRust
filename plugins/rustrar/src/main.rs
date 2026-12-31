//! rustrar binary: a thin shell over the engine in `lib.rs`. It parses (pure, in
//! `args.rs`), then either opens the window (`gui.rs`, Windows) or runs one job and
//! reports it — a message box for the right-click verbs, the console for `--list`.
#![cfg_attr(windows, windows_subsystem = "windows")]
#![allow(unsafe_op_in_unsafe_fn)]

#[cfg(windows)]
#[macro_use]
extern crate winrust_common;

#[cfg(windows)]
mod gui;

use std::path::{Path, PathBuf};

use rustrar::{Report, args::Action, format, pack, safe, unpack};

fn main() {
    #[cfg(windows)]
    let args: Vec<String> = winrust_common::launch::args().skip(1).collect();
    #[cfg(not(windows))]
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match rustrar::args::parse(&args) {
        Ok(action) => run(action),
        Err(e) => report(Err(e)),
    };
    std::process::exit(code);
}

fn run(action: Action) -> i32 {
    match action {
        Action::Window => open(None),
        Action::Open(archive) => open(Some(archive)),
        Action::Help => {
            println!("{}", rustrar::args::USAGE);
            0
        }
        Action::List(archive) => match unpack::list(&archive) {
            Ok(entries) => {
                for e in entries {
                    println!("{:>12}  {}", e.size, e.name);
                }
                0
            }
            Err(e) => report(Err(e)),
        },
        Action::ExtractHere(archive) => {
            let out = archive.parent().map_or_else(|| PathBuf::from("."), Path::to_path_buf);
            report(extracted(&archive, &out))
        }
        Action::ExtractToFolder(archive) => {
            let dir = archive.parent().map_or_else(PathBuf::new, Path::to_path_buf);
            let out = safe::unused(dir.join(format::stem(&archive)));
            report(extracted(&archive, &out))
        }
        Action::Extract(archive, out) => report(extracted(&archive, &out)),
        Action::Pack(dest, inputs) => report(packed(&dest, &inputs)),
        Action::CompressSibling(ending, input) => {
            let dest = pack::sibling_dest(&input, ending);
            report(packed(&dest, &[input]))
        }
    }
}

fn extracted(archive: &Path, out: &Path) -> Result<String, String> {
    let report = unpack::extract(archive, out)?;
    Ok(done_text(&report, out))
}

fn packed(dest: &Path, inputs: &[PathBuf]) -> Result<String, String> {
    pack::pack(dest, inputs)?;
    Ok(created_text(dest))
}

#[cfg(windows)]
fn open(archive: Option<PathBuf>) -> i32 {
    gui::run(archive)
}

#[cfg(not(windows))]
fn open(_archive: Option<PathBuf>) -> i32 {
    println!("{}", rustrar::args::USAGE);
    0
}

/// A job's outcome: printed where a console exists, a message box where it does not.
fn report(result: Result<String, String>) -> i32 {
    match result {
        Ok(text) => {
            #[cfg(windows)]
            gui::message(&text, false);
            #[cfg(not(windows))]
            println!("{text}");
            0
        }
        Err(e) => {
            #[cfg(windows)]
            gui::message(&e, true);
            #[cfg(not(windows))]
            eprintln!("rustrar: {e}");
            1
        }
    }
}

#[cfg(windows)]
fn done_text(report: &Report, out: &Path) -> String {
    let (files, bytes, dir) = (report.files, report.bytes, out.display());
    let mut text = tf!(
        "Распаковано файлов: {files} ({bytes} байт) в {dir}",
        "Extracted {files} files ({bytes} bytes) to {dir}",
        zh: "已解压 {files} 个文件（{bytes} 字节）到 {dir}",
        tw: "已解壓縮 {files} 個檔案（{bytes} 位元組）到 {dir}");
    if report.skipped_links > 0 {
        let n = report.skipped_links;
        text += &tf!(
            ". Символические ссылки пропущены: {n}.",
            ". Symbolic links left out: {n}.",
            zh: "。跳过了 {n} 个符号链接。",
            tw: "。略過了 {n} 個符號連結。");
    }
    text
}

#[cfg(not(windows))]
fn done_text(report: &Report, out: &Path) -> String {
    format!("Extracted {} files ({} bytes) to {}", report.files, report.bytes, out.display())
}

#[cfg(windows)]
fn created_text(dest: &Path) -> String {
    let dest = dest.display();
    tf!("Создан архив {dest}", "Created {dest}", zh: "已创建压缩包 {dest}", tw: "已建立壓縮檔 {dest}")
}

#[cfg(not(windows))]
fn created_text(dest: &Path) -> String {
    format!("Created {}", dest.display())
}
