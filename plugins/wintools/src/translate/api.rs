//! Translation through the free MyMemory API (`api.mymemory.translated.net`) over WinINet: no key, no new crate.
//! The text is sent to that service; the window says so. Long text is split into pieces the API accepts.
use crate::gui::w;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{Foundation::GetLastError, Networking::WinInet::*};
use winrust_common::{t, tf};

/// The languages offered as targets: (MyMemory code, label). Labels stay in their own language.
pub(super) const TARGETS: [(&str, &str); 8] = [
    ("zh-CN", "中文（简体）"),
    ("zh-TW", "中文（繁體）"),
    ("en", "English"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("ru", "Русский"),
    ("fr", "Français"),
    ("de", "Deutsch"),
];

/// The source language guessed from the script of the text; MyMemory has no reliable autodetect.
fn detect(text: &str) -> &'static str {
    let (mut kana, mut hangul, mut han, mut cyrillic, mut arabic) = (0, 0, 0, 0, 0);
    for c in text.chars() {
        match c {
            '\u{3040}'..='\u{30ff}' => kana += 1,
            '\u{ac00}'..='\u{d7af}' => hangul += 1,
            '\u{4e00}'..='\u{9fff}' => han += 1,
            '\u{0400}'..='\u{04ff}' => cyrillic += 1,
            '\u{0600}'..='\u{06ff}' => arabic += 1,
            _ => {}
        }
    }
    // kana settles Japanese even when most characters are kanji
    if kana > 0 {
        "ja"
    } else if hangul > 0 {
        "ko"
    } else if han > 0 {
        "zh-CN"
    } else if cyrillic > 0 {
        "ru"
    } else if arabic > 0 {
        "ar"
    } else {
        "en"
    }
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Pieces of one line, each short enough for the API (500 characters) and for a WinINet URL once encoded;
/// split at a sentence end or a space where one is near. The pieces join back to the line, spaces aside.
fn chunks(line: &str) -> Vec<String> {
    const BUDGET: usize = 1400; // encoded bytes
    let mut out = Vec::new();
    let mut rest = line;
    while !rest.is_empty() {
        let mut used = 0;
        let mut cut = rest.len();
        for (i, c) in rest.char_indices() {
            let n = if c.is_ascii() && !matches!(c, ' ' | '&' | '+' | '#' | '%') { 1 } else { c.len_utf8() * 3 };
            if used + n > BUDGET {
                cut = i;
                break;
            }
            used += n;
        }
        if cut < rest.len() {
            // back up to the last sentence end or space in the second half of the piece
            let head = &rest[..cut];
            if let Some(at) = head.rfind(|c| "。！？.!? ".contains(c)).filter(|&at| at > cut / 2) {
                cut = at + head[at..].chars().next().map_or(1, char::len_utf8);
            }
        }
        let (piece, tail) = rest.split_at(cut);
        if !piece.trim().is_empty() {
            out.push(piece.trim().to_string());
        }
        rest = tail.trim_start();
    }
    out
}

/// The translated text out of a MyMemory answer; Err carries what the service said (quota, bad language, …).
fn parse(json: &str) -> Result<String, String> {
    let status = json.split("\"responseStatus\"").nth(1).and_then(|s| s.split(|c: char| !c.is_ascii_digit()).find(|n| !n.is_empty())).and_then(|n| n.parse::<u32>().ok());
    let text = json_string(json, "translatedText").unwrap_or_default();
    if status == Some(200) && !text.is_empty() {
        Ok(unescape_html(&text))
    } else if text.is_empty() {
        Err(t!("Служба перевода ответила непонятно. Попробуйте ещё раз позже.", "The translation service answered with something unreadable. Try again later.", zh: "翻译服务返回了无法理解的内容，请稍后再试。", tw: "翻譯服務回傳了無法理解的內容，請稍後再試。").into())
    } else {
        Err(text)
    }
}

/// The value of `"key": "…"` in a JSON text, unescaped; None when absent or malformed.
fn json_string(json: &str, key: &str) -> Option<String> {
    let at = json.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = json[at..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let hex = |chars: &mut std::str::Chars| u32::from_str_radix(&chars.by_ref().take(4).collect::<String>(), 16).ok();
                    let first = hex(&mut chars)?;
                    if (0xd800..0xdc00).contains(&first) {
                        // a surrogate pair: \uD83D\uDE00
                        let mut tail = chars.clone();
                        if tail.next() == Some('\\') && tail.next() == Some('u') {
                            if let Some(second) = hex(&mut tail) {
                                if let Some(c) = char::from_u32(0x10000 + ((first - 0xd800) << 10) + second.wrapping_sub(0xdc00)) {
                                    chars = tail;
                                    out.push(c);
                                    continue;
                                }
                            }
                        }
                        out.push('\u{fffd}');
                    } else {
                        out.push(char::from_u32(first).unwrap_or('\u{fffd}'));
                    }
                }
                c => out.push(c),
            },
            c => out.push(c),
        }
    }
}

fn unescape_html(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

struct Handle(*mut std::ffi::c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { InternetCloseHandle(self.0) };
        }
    }
}

fn offline(code: u32) -> String {
    tf!("Нет связи со службой перевода (ошибка {code}). Проверьте интернет и попробуйте ещё раз.", "Could not reach the translation service (error {code}). Check the connection and try again.", zh: "无法连接翻译服务（错误 {code}）。请检查网络后重试。", tw: "無法連線翻譯服務（錯誤 {code}）。請檢查網路後重試。")
}

/// One GET, as text. The answer is small; anything past a megabyte is not a translation.
fn fetch(url: &str) -> Result<String, String> {
    unsafe {
        let net = Handle(InternetOpenW(w("WinRust").as_ptr(), INTERNET_OPEN_TYPE_PRECONFIG, null(), null(), 0));
        if net.0.is_null() {
            return Err(offline(GetLastError()));
        }
        let ms = 15_000u32;
        for opt in [INTERNET_OPTION_CONNECT_TIMEOUT, INTERNET_OPTION_RECEIVE_TIMEOUT] {
            InternetSetOptionW(net.0, opt, &ms as *const u32 as _, 4);
        }
        const FLAGS: u32 = INTERNET_FLAG_NO_AUTH | INTERNET_FLAG_NO_COOKIES | INTERNET_FLAG_NO_UI | INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE;
        let h = Handle(InternetOpenUrlW(net.0, w(url).as_ptr(), null(), 0, FLAGS, 0));
        if h.0.is_null() {
            return Err(offline(GetLastError()));
        }
        let (mut code, mut n) = (0u32, 4u32);
        if HttpQueryInfoW(h.0, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, &mut code as *mut u32 as _, &mut n, null_mut()) == 0 {
            return Err(offline(GetLastError()));
        }
        if code != 200 {
            return Err(tf!("Служба перевода ответила {code}. Попробуйте ещё раз позже.", "The translation service answered {code}. Try again later.", zh: "翻译服务返回 {code}，请稍后再试。", tw: "翻譯服務回傳 {code}，請稍後再試。"));
        }
        let (mut out, mut buf) = (Vec::new(), vec![0u8; 16 << 10]);
        loop {
            let (mut ready, mut got) = (0u32, 0u32);
            if InternetQueryDataAvailable(h.0, &mut ready, 0, 0) == 0 || InternetReadFile(h.0, buf.as_mut_ptr() as _, ready.min(buf.len() as u32), &mut got) == 0 {
                return Err(offline(GetLastError()));
            }
            if got == 0 {
                break;
            }
            out.extend_from_slice(&buf[..got as usize]);
            if out.len() > (1 << 20) {
                return Err(offline(0));
            }
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }
}

/// Translates `text` into `target` (a TARGETS code), line by line, on the calling thread.
pub(super) fn translate(text: &str, target: &str) -> Result<String, String> {
    let source = detect(text);
    if source == target {
        return Err(t!("Текст уже на выбранном языке (или похож на него). Выберите другой язык.", "The text already looks like the chosen language. Pick another language.", zh: "文本看起来已经是所选语言了，请选择其他语言。", tw: "文字看起來已經是所選語言了，請選擇其他語言。").into());
    }
    let mut lines = Vec::new();
    for line in text.lines() {
        let mut done = Vec::new();
        for piece in chunks(line.trim()) {
            let url = format!("https://api.mymemory.translated.net/get?q={}&langpair={source}|{target}", encode(&piece));
            done.push(parse(&fetch(&url)?)?);
        }
        lines.push(done.join(" "));
    }
    Ok(lines.join("\r\n"))
}

#[cfg(test)]
mod tests {
    use super::{chunks, detect, encode, parse};

    #[test]
    fn the_script_names_the_source_language() {
        assert_eq!(detect("你好世界"), "zh-CN");
        assert_eq!(detect("こんにちは世界"), "ja");
        assert_eq!(detect("안녕하세요"), "ko");
        assert_eq!(detect("Привет"), "ru");
        assert_eq!(detect("Hello world"), "en");
        assert_eq!(detect("12345"), "en");
    }

    #[test]
    fn encoding_keeps_only_unreserved_bytes() {
        assert_eq!(encode("a b&c"), "a%20b%26c");
        assert_eq!(encode("中"), "%E4%B8%AD");
    }

    #[test]
    fn chunks_fit_the_url_budget_and_keep_the_text() {
        let line = "你好世界。".repeat(200);
        let pieces = chunks(&line);
        assert!(pieces.len() > 1);
        assert!(pieces.iter().all(|p| encode(p).len() <= 1400));
        assert_eq!(pieces.concat(), line);
        assert_eq!(chunks("  short  "), ["short"]);
        assert!(chunks("").is_empty());
    }

    #[test]
    fn a_good_answer_gives_its_text_unescaped() {
        let json = r#"{"responseData":{"translatedText":"Hello \"world\" \u4e16\u754c 😀 &#39;ok&#39;"},"responseStatus":200}"#;
        assert_eq!(parse(json).unwrap(), "Hello \"world\" 世界 😀 'ok'");
    }

    #[test]
    fn a_refusal_says_what_the_service_said() {
        let json = r#"{"responseData":{"translatedText":"QUERY LENGTH LIMIT EXCEEDED"},"responseStatus":403}"#;
        assert_eq!(parse(json).unwrap_err(), "QUERY LENGTH LIMIT EXCEEDED");
        assert!(parse("not json").is_err());
        assert!(parse(r#"{"responseStatus":200}"#).is_err());
    }
}
