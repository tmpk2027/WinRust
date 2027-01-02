//! Folder and file names that are already mojibake on disk: an old extractor read a ZIP whose entry names were
//! UTF-8 as if they were GBK (code page 936), so the UTF-16 name NTFS holds is displaced, rare-looking Han
//! (游戏 became 娓告垙). Nothing here renames anything: `display_name` only repairs what is shown, by encoding the
//! shown characters back to the GBK bytes they came from and reading those bytes as UTF-8. The real name stays
//! the identity every open, copy, delete and right-click works on; renaming to the repaired name is a separate,
//! confirmed action in the file manager.
//!
//! Detection is deliberately conservative — a name is repaired only when every check holds, so an ordinary
//! Chinese, Japanese, Korean, Russian or accented name, and a name with genuinely rare characters, is shown
//! as it is. A missed repair costs nothing; a wrong one would hide the real name.

use std::{borrow::Cow, collections::HashMap, sync::{Mutex, OnceLock}};

const CP_GBK: u32 = 936;

/// `s` in GBK, strictly: a character GBK cannot say (or can only say by best fit) is `None`, never a `?`.
/// WC_ERR_INVALID_CHARS cannot be used here: it is only valid for CP_UTF8 and GB18030, and with code page
/// 936 the whole conversion fails with ERROR_INVALID_FLAGS — strictness comes from WC_NO_BEST_FIT_CHARS
/// plus the used-default flag instead.
fn gbk_bytes(s: &str) -> Option<Vec<u8>> {
    use windows_sys::Win32::Globalization::{WC_NO_BEST_FIT_CHARS, WideCharToMultiByte};
    let wide: Vec<u16> = s.encode_utf16().collect();
    let len = i32::try_from(wide.len()).ok()?;
    let mut used_default = 0;
    let need = unsafe { WideCharToMultiByte(CP_GBK, WC_NO_BEST_FIT_CHARS, wide.as_ptr(), len, std::ptr::null_mut(), 0, std::ptr::null(), &mut used_default) };
    if need <= 0 || used_default != 0 { return None; }
    let mut out = vec![0u8; need as usize];
    let written = unsafe { WideCharToMultiByte(CP_GBK, WC_NO_BEST_FIT_CHARS, wide.as_ptr(), len, out.as_mut_ptr(), need, std::ptr::null(), &mut used_default) };
    (written == need && used_default == 0).then_some(out)
}

/// GBK `bytes` as text, strictly: an invalid pair is `None`, never a replacement character.
fn gbk_text(bytes: &[u8]) -> Option<String> {
    use windows_sys::Win32::Globalization::{MB_ERR_INVALID_CHARS, MultiByteToWideChar};
    let len = i32::try_from(bytes.len()).ok()?;
    let mut wide = vec![0u16; bytes.len()]; // each GBK pair is one UTF-16 unit, each single byte too
    let written = unsafe { MultiByteToWideChar(CP_GBK, MB_ERR_INVALID_CHARS, bytes.as_ptr(), len, wide.as_mut_ptr(), len) };
    if written <= 0 { return None; }
    String::from_utf16(&wide[..written as usize]).ok()
}

/// A GB2312 level-1 character (the 3,755 commonest Han): GBK lead B0-D7, trail A1-FE. A name written in
/// ordinary Chinese is mostly these; the displaced characters of a mojibake name mostly are not.
fn level1(pair: &[u8; 2]) -> bool { matches!(pair, [0xB0..=0xD7, 0xA1..=0xFE]) }

fn han(c: char) -> bool { ('\u{4E00}'..='\u{9FFF}').contains(&c) }

/// Punctuation a repaired Chinese name may hold besides Han. Anything else (kana, hangul, Cyrillic, box
/// drawing, fullwidth Latin) in the result means the bytes were not UTF-8 Chinese after all.
fn repaired_punct(c: char) -> bool {
    matches!(c, '、' | '，' | '。' | '·' | '・' | '：' | '；' | '？' | '！' | '…' | '—' | '～' | '「' | '」' | '『' | '』'
        | '【' | '】' | '《' | '》' | '〈' | '〉' | '（' | '）' | '〇' | '々')
}

/// The repaired text of one run of non-ASCII characters, or `None` when the run is not certainly mojibake.
fn repair_run(run: &str) -> Option<String> {
    let chars = run.chars().count();
    // Two Han are six UTF-8 bytes, read as GBK three characters: a shorter run cannot be a whole repair,
    // and one Han alone never survives the misreading intact (its third byte pairs with what follows).
    if chars < 3 { return None; }
    let bytes = gbk_bytes(run)?;
    if bytes.len() != chars * 2 { return None; } // every character must be a two-byte GBK character
    // Most of the run must be outside the common characters. A readable Chinese name is mostly level-1,
    // and a level-1 lead byte (B0-D7) can never start the three-byte UTF-8 of a Han character anyway.
    let rare = bytes.as_chunks::<2>().0.iter().filter(|pair| !level1(pair)).count();
    if rare * 2 <= chars { return None; }
    let text = std::str::from_utf8(&bytes).ok()?;
    let (mut han_count, mut punct) = (0, 0);
    for c in text.chars() {
        if han(c) { han_count += 1; }
        else if ('\u{3400}'..='\u{4DBF}').contains(&c) { /* a rarer Han beside common ones */ }
        else if repaired_punct(c) { punct += 1; }
        else { return None; }
    }
    if han_count < 2 || punct >= han_count { return None; }
    // The repaired name must itself be sayable in GBK, and reading its UTF-8 bytes as GBK must give the
    // run back exactly: the repair is then lossless and the original is recoverable, not a guess.
    if gbk_bytes(text).is_none_or(|b| b.len() != text.chars().count() * 2) { return None; }
    (gbk_text(text.as_bytes()).as_deref() == Some(run)).then(|| text.to_string())
}

/// Brackets around a name are separators, like ASCII: 【娓告垙】 repairs inside them, and a bracket that was
/// itself part of a mojibake run only costs that repair, never causes a wrong one.
fn separator(c: char) -> bool {
    c.is_ascii() || matches!(c, '【' | '】' | '《' | '》' | '「' | '」' | '『' | '』' | '〈' | '〉' | '（' | '）' | '［' | '］' | '｛' | '｝')
}

fn compute_display(name: &str) -> Option<String> {
    let mut out = String::with_capacity(name.len());
    let mut run = String::new();
    let mut changed = false;
    let mut flush = |run: &mut String, out: &mut String| {
        match repair_run(run) {
            Some(fixed) => { changed = true; out.push_str(&fixed); }
            None => out.push_str(run),
        }
        run.clear();
    };
    for c in name.chars() {
        if separator(c) {
            if !run.is_empty() { flush(&mut run, &mut out); }
            out.push(c);
        } else {
            run.push(c);
        }
    }
    if !run.is_empty() { flush(&mut run, &mut out); }
    changed.then_some(out)
}

/// Shown names are asked for on every paint of every row, and the answer for a name never changes:
/// remember it (bounded; a full cache is simply dropped).
fn cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `name` as it should be shown: a mojibake run repaired, everything else exactly as it is. Display only —
/// the caller keeps working on the real `name` for every file operation.
/// A console program's output bytes as text: netsh and friends write in
/// the OEM code page, not UTF-8 — lossy UTF-8 turned their reason lines
/// into replacement characters. UTF-8 that already parses stays as is.
pub fn decode_console(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    use windows_sys::Win32::Globalization::{CP_OEMCP, MultiByteToWideChar};
    let len = i32::try_from(bytes.len()).unwrap_or(i32::MAX);
    let mut wide = vec![0u16; bytes.len()];
    let written = unsafe { MultiByteToWideChar(CP_OEMCP, 0, bytes.as_ptr(), len, wide.as_mut_ptr(), len) };
    if written <= 0 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    String::from_utf16_lossy(&wide[..written as usize])
}

pub fn display_name(name: &str) -> Cow<'_, str> {
    if name.is_ascii() { return Cow::Borrowed(name); }
    if let Ok(map) = cache().lock() {
        if let Some(hit) = map.get(name) {
            return hit.as_deref().map_or(Cow::Borrowed(name), |fixed| Cow::Owned(fixed.to_string()));
        }
    }
    let fixed = compute_display(name);
    if let Ok(mut map) = cache().lock() {
        if map.len() >= 8192 { map.clear(); }
        map.insert(name.to_string(), fixed.clone());
    }
    fixed.map_or(Cow::Borrowed(name), Cow::Owned)
}

/// The repaired name, when `name` is certainly mojibake: what a confirmed rename would rename it to.
pub fn repaired_name(name: &str) -> Option<String> {
    match display_name(name) {
        Cow::Owned(fixed) => Some(fixed),
        Cow::Borrowed(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_names_read_as_gbk_are_repaired() {
        // each left side is the right side's UTF-8 bytes decoded as GBK, as an old extractor left it
        for (mojibake, fixed) in [
            ("娓告垙", "游戏"), ("璧涘崥鏈嬪厠", "赛博朋克"), ("鎴戠殑涓栫晫", "我的世界"),
            ("鑻遍泟鑱旂洘", "英雄联盟"), ("缁濆湴姹傜敓", "绝地求生"), ("姘稿姭鏃犻棿", "永劫无间"),
            ("楦ｆ疆", "鸣潮"), ("宕╁潖鏄熺┕閾侀亾", "崩坏星穹铁道"), ("鑳￠椆鍘ㄦ埧", "胡闹厨房"),
            ("娉版媺鐟炰簹", "泰拉瑞亚"), ("楗ヨ崚", "饥荒"),
            ("涓嬭浇", "下载"), ("鏂囨。", "文档"), ("鍥剧墖", "图片"), ("闊充箰", "音乐"),
            ("妗岄潰", "桌面"), ("澶囦唤", "备份"), ("閬婃埐", "遊戲"), ("涓嬭級", "下載"),
        ] {
            assert_eq!(repaired_name(mojibake).as_deref(), Some(fixed), "{mojibake}");
        }
    }

    #[test]
    fn mixed_names_repair_only_the_mojibake_run() {
        assert_eq!(display_name("娓告垙2024"), "游戏2024");
        assert_eq!(display_name("[娓告垙] v2"), "[游戏] v2");
        assert_eq!(display_name("【娓告垙】"), "【游戏】");
        assert_eq!(display_name("娓告垙.exe"), "游戏.exe");
        assert_eq!(display_name("factorio 寮傛槦宸ュ巶"), "factorio 异星工厂");
        assert_eq!(display_name(r"D:\娓告垙\璧涘崥鏈嬪厠"), r"D:\游戏\赛博朋克"); // a whole path, component by component
        assert_eq!(display_name("游戏 娓告垙"), "游戏 游戏"); // a correct run beside a mojibake one
    }

    #[test]
    fn ordinary_names_are_never_repaired() {
        for name in [
            // ordinary Chinese, including the very names above written correctly
            "游戏", "最新版", "新建文件夹", "我的世界", "英雄联盟", "绝地求生", "赛博朋克2077",
            "文档", "下载", "备份", "家庭照片", "工作资料", "游戏2024", "【游戏】", "游戏.exe",
            // genuinely rare characters, alone and in a row
            "龘", "龘龘龘", "鑫淼焱", "垚犇骉", "䶮", "𠮷野家",
            // Japanese, Korean, Russian, accented Latin, emoji
            "東京", "大阪", "日本語", "吉田", "山田", "한국어", "Привет", "café", "naïve", "Æthel", "🎮游戏",
            // nothing to repair
            "", "a", "123.txt", "Steam", ".lnk",
            // a correct run directly against a mojibake one: not certainly mojibake, left alone
            "游戏娓告垙",
        ] {
            assert_eq!(display_name(name), name, "{name}");
            assert_eq!(repaired_name(name), None, "{name}");
        }
    }
}
