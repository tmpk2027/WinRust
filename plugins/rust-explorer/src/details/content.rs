//! What the preview area shows for one file, and the text behind a text / document preview: plain text read
//! (UTF-8, UTF-16 or the system code page, so a GBK .txt on a Chinese system reads right), Office Open XML and
//! PDF / old Office through `winrust_common::extract` (the same extractor the content search uses), and a small
//! RTF stripper. Everything is capped: the pane shows a scaled-down first page, never the whole file.
use super::*;
use std::io::Read;

/// How one selected file is previewed on the right of the list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PreviewKind {
    None,  // folders, drives, several items: the type icon only
    Image, // pictures, icons, videos, programs: their own image / thumbnail, fitted whole
    Page,  // documents: the shell's page thumbnail when it has one, else the extracted text as a page
    Text,  // text and code: the first page of text, shrunk to fit
    Icon,  // any other file: its icon, large and centered
}

fn ext_of(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase()
}

const TEXT_EXTS: &[&str] = &[
    "txt", "text", "md", "markdown", "log", "ini", "cfg", "conf", "toml", "yaml", "yml", "json", "jsonc",
    "xml", "html", "htm", "css", "scss", "less", "js", "mjs", "cjs", "ts", "tsx", "jsx", "vue", "svelte",
    "rs", "py", "rb", "php", "pl", "pm", "sh", "bash", "zsh", "bat", "cmd", "ps1", "psm1", "c", "h", "cpp",
    "cxx", "hpp", "cs", "java", "kt", "kts", "go", "swift", "scala", "lua", "sql", "r", "csv", "tsv", "srt",
    "vtt", "ass", "lrc", "reg", "inf", "gitignore", "gitattributes", "editorconfig", "properties", "env",
];
const DOC_EXTS: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "rtf", "epub", "xps", "oxps",
    "djvu", "mobi", "azw3", "chm", "wps", "et", "dps",
];
const IMAGE_EXTS: &[&str] = &[
    "ico", "cur", "ani", "svg", "exe", "dll", "scr", "cpl", "lnk", "msc", "mp4", "mkv", "avi", "mov", "wmv",
    "webm", "m4v", "mpg", "mpeg", "3gp", "ts", // .ts is listed as text too; a video .ts still shows its frame
];

/// The preview kind of one file (never a folder; the caller decides that).
pub(super) fn preview_kind(p: &Path) -> PreviewKind {
    if is_picture(p) { return PreviewKind::Image; }
    let ext = ext_of(p);
    if DOC_EXTS.contains(&ext.as_str()) { return PreviewKind::Page; }
    if ext == "ts" {
        // TypeScript source is small text; a transport-stream video is not
        let big = fs::metadata(p).is_ok_and(|m| m.len() > 4 << 20);
        return if big { PreviewKind::Image } else { PreviewKind::Text };
    }
    if TEXT_EXTS.contains(&ext.as_str()) { return PreviewKind::Text; }
    if IMAGE_EXTS.contains(&ext.as_str()) { return PreviewKind::Image; }
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_ascii_lowercase();
    if matches!(name.as_str(), "dockerfile" | "makefile" | "readme" | "license" | "licence" | "changelog" | "authors") {
        return PreviewKind::Text;
    }
    PreviewKind::Icon
}

/// A shell image that is a document page rather than the square type icon: clearly taller than wide.
pub(super) fn page_like(w: i32, h: i32) -> bool { w > 0 && h * 20 > w * 21 }

const MAX_CHARS: usize = 3500; // a scaled-down first page, not the whole file
const MAX_LINES: usize = 140;

/// Keeps the head of `text`, tidied for the pane: no control characters but newlines, tabs as spaces.
fn tidy(text: &str) -> Option<String> {
    let mut out = String::new();
    for (lines, line) in text.lines().enumerate() {
        if lines >= MAX_LINES || out.chars().count() >= MAX_CHARS { break; }
        let clean: String = line.chars().map(|c| if c == '\t' { ' ' } else { c }).filter(|c| !c.is_control()).collect();
        if !out.is_empty() { out.push('\n'); }
        out.push_str(clean.trim_end());
    }
    let out: String = out.chars().take(MAX_CHARS).collect();
    (!out.trim().is_empty()).then_some(out)
}

/// Bytes of a text file as text: BOM first, then UTF-8, then the system code page (GBK on a Chinese system).
fn decode_text(data: &[u8]) -> Option<String> {
    let be = data.starts_with(b"\xfe\xff");
    if be || data.starts_with(b"\xff\xfe") {
        let unit = if be { u16::from_be_bytes } else { u16::from_le_bytes };
        let units: Vec<u16> = data[2..].as_chunks::<2>().0.iter().map(|c| unit(*c)).collect();
        return Some(String::from_utf16_lossy(&units));
    }
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    if data[..data.len().min(8192)].contains(&0) { return None; } // binary, not text
    if let Ok(s) = std::str::from_utf8(data) { return Some(s.to_string()); }
    let lossy = String::from_utf8_lossy(data);
    let bad = lossy.matches(char::REPLACEMENT_CHARACTER).count();
    if bad * 50 < lossy.chars().count().max(1) { return Some(lossy.into_owned()); } // a cut-off tail, mostly UTF-8
    // not UTF-8: the system code page
    use windows_sys::Win32::Globalization::{CP_ACP, MultiByteToWideChar};
    let mut wide = vec![0u16; data.len()];
    let n = unsafe { MultiByteToWideChar(CP_ACP, 0, data.as_ptr(), data.len() as i32, wide.as_mut_ptr(), wide.len() as i32) };
    (n > 0).then(|| String::from_utf16_lossy(&wide[..n as usize]))
}

/// The readable text of an RTF file: control words and font/colour/style groups dropped, \par kept as a line.
fn rtf_text(data: &[u8]) -> String {
    let s = String::from_utf8_lossy(data);
    let mut out = String::new();
    let mut skip: Vec<bool> = vec![false]; // per group: inside a group whose text is not the document's
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => skip.push(*skip.last().unwrap_or(&false)),
            '}' => { if skip.len() > 1 { skip.pop(); } }
            '\\' => {
                match chars.peek() {
                    Some('{') | Some('}') | Some('\\') => {
                        let lit = chars.next().unwrap();
                        if !skip.last().copied().unwrap_or(false) { out.push(lit); }
                    }
                    Some('\'') => {
                        chars.next();
                        let hex: String = chars.by_ref().take(2).collect();
                        if !skip.last().copied().unwrap_or(false) {
                            if let Ok(b) = u8::from_str_radix(&hex, 16) { out.push(b as char); }
                        }
                    }
                    Some('*') => { chars.next(); if let Some(top) = skip.last_mut() { *top = true; } }
                    _ => {
                        let mut word = String::new();
                        while chars.peek().is_some_and(|c| c.is_ascii_alphabetic()) { word.push(chars.next().unwrap()); }
                        let mut neg = false;
                        if chars.peek() == Some(&'-') { neg = true; chars.next(); }
                        let mut num = String::new();
                        while chars.peek().is_some_and(|c| c.is_ascii_digit()) { num.push(chars.next().unwrap()); }
                        let _ = (neg, num);
                        if chars.peek() == Some(&' ') { chars.next(); } // one space is the delimiter
                        if matches!(word.as_str(), "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict" | "object") {
                            if let Some(top) = skip.last_mut() { *top = true; }
                        } else if !skip.last().copied().unwrap_or(false) {
                            match word.as_str() {
                                "par" | "line" => out.push('\n'),
                                "tab" => out.push(' '),
                                "u" => {} // the fallback character after it is what shows; close enough for a preview
                                _ => {}
                            }
                        }
                    }
                }
            }
            '\r' | '\n' => {}
            _ => if !skip.last().copied().unwrap_or(false) { out.push(c); },
        }
        if out.chars().count() >= MAX_CHARS * 2 { break; }
    }
    out
}

fn read_head(path: &Path, cap: u64) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    fs::File::open(path).ok()?.take(cap).read_to_end(&mut buf).ok()?;
    Some(buf)
}

/// The first page of text of a text / document file, or None when there is none to show. Worker thread only:
/// a PDF goes through the isolated filter process, which can take a while.
pub(super) fn content_text(path: &Path) -> Option<String> {
    use std::os::windows::fs::MetadataExt;
    let meta = fs::metadata(path).ok()?;
    if meta.file_attributes() & 0x0044_0000 != 0 { return None; } // online-only: reading would download it
    let ext = ext_of(path);
    let text = match ext.as_str() {
        "docx" | "xlsx" | "pptx" | "pdf" | "doc" | "xls" | "ppt" if meta.len() <= 32 << 20 => {
            winrust_common::extract::text_original(&path.to_string_lossy())?
        }
        "rtf" => rtf_text(&read_head(path, 512 << 10)?),
        _ if preview_kind(path) == PreviewKind::Text => decode_text(&read_head(path, 192 << 10)?)?,
        _ => return None,
    };
    tidy(&text)
}

/// The font size (DIP) at which `text` fits whole into an `inner_w` × `inner_h` DIP page, shrunk as needed
/// down to a floor; past the floor the page shows its head, clipped.
pub(super) fn text_font_dip(text: &str, inner_w: i32, inner_h: i32) -> i32 {
    // display units per line: a CJK character is one font-size wide, an ASCII one about half
    let units: Vec<f32> = text.lines().map(|l| l.chars().map(|c| if (c as u32) < 0x2E80 { 0.55 } else { 1.0 }).sum()).collect();
    for size in [13, 12, 11, 10, 9, 8, 7] {
        let per_line = (inner_w as f32 / size as f32).max(4.0);
        let lines: f32 = units.iter().map(|u| (u / per_line).ceil().max(1.0)).sum();
        if lines * size as f32 * 1.35 <= inner_h as f32 { return size; }
    }
    7
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_preview_by_kind() {
        let k = |n: &str| preview_kind(Path::new(n));
        assert!(k(r"C:\a\notes.txt") == PreviewKind::Text && k(r"C:\a\main.rs") == PreviewKind::Text);
        assert!(k(r"C:\a\report.pdf") == PreviewKind::Page && k(r"C:\a\sheet.xlsx") == PreviewKind::Page);
        assert!(k(r"C:\a\icon.ico") == PreviewKind::Image && k(r"C:\a\app.exe") == PreviewKind::Image);
        assert!(k(r"C:\a\photo.jpg") == PreviewKind::Image && k(r"C:\a\clip.mp4") == PreviewKind::Image);
        assert!(k(r"C:\a\data.bin") == PreviewKind::Icon && k(r"C:\a\Dockerfile") == PreviewKind::Text);
        assert!(page_like(248, 350) && !page_like(256, 256) && !page_like(350, 248));
    }

    #[test]
    fn text_decodes_and_rtf_strips() {
        assert_eq!(decode_text("你好\nworld".as_bytes()).as_deref(), Some("你好\nworld"));
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("你好".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(decode_text(&utf16).as_deref(), Some("你好"));
        assert!(decode_text(b"a\0b").is_none(), "binary is not text");
        let rtf = r"{\rtf1\ansi{\fonttbl{\f0 Arial;}}\f0\fs24 Hello\par World}";
        assert_eq!(rtf_text(rtf.as_bytes()).trim(), "Hello\nWorld");
    }

    #[test]
    fn a_page_shrinks_to_fit_whole() {
        assert_eq!(text_font_dip("one line", 240, 300), 13);
        let many = "一行文字\n".repeat(60);
        let size = text_font_dip(&many, 240, 300);
        assert!((7..13).contains(&size), "{size}");
        assert_eq!(text_font_dip(&"x".repeat(100_000), 240, 300), 7);
    }
}
