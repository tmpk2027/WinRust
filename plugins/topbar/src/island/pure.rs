//! Pure rules of the island's home panel: login-code extraction, natural-language events
//! and privacy-in-use. No Windows calls, so every rule is host-tested. Written from the
//! feature idea only; no third-party code.

/// A login code in a notification, if it really looks like one: a code word must be present and the
/// digits (4-8, optionally split by a space or dash) must stand near it. Years and long numbers
/// (phone numbers, order numbers) are not codes. The code never leaves this machine: the caller
/// only puts it on the local clipboard when the user clicks.
pub(crate) fn extract_code(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    let words = ["验证码", "驗證碼", "校验码", "校驗碼", "动态码", "動態碼", "verification code", "security code", "one-time code", "one time code", "login code", "otp", "код подтверждения"];
    let at = words.iter().filter_map(|w| low.find(w).map(|i| (i, i + w.len()))).min_by_key(|(i, _)| *i)?;
    // search a window around the code word (byte offsets, snapped to char boundaries)
    let mut lo = at.0.saturating_sub(24);
    while lo > 0 && !text.is_char_boundary(lo) { lo -= 1; }
    let mut hi = (at.1 + 48).min(text.len());
    while hi < text.len() && !text.is_char_boundary(hi) { hi += 1; }
    let win = &text[lo..hi];
    let bytes: Vec<char> = win.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let mut j = i;
            let mut digits = String::new();
            while j < bytes.len() && (bytes[j].is_ascii_digit() || ((bytes[j] == ' ' || bytes[j] == '-') && digits.len() >= 3 && j + 1 < bytes.len() && bytes[j + 1].is_ascii_digit())) {
                if bytes[j].is_ascii_digit() { digits.push(bytes[j]); }
                j += 1;
            }
            if (4..=8).contains(&digits.len()) && !(digits.len() == 4 && digits.starts_with("20")) {
                return Some(digits);
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }
    None
}

/// Days in a month (proleptic Gregorian).
fn month_days(y: i32, m: i32) -> i32 {
    match m { 1 | 3 | 5 | 7 | 8 | 10 | 12 => 31, 4 | 6 | 9 | 11 => 30, 2 => if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) { 29 } else { 28 }, _ => 30 }
}
pub(super) fn add_days((mut y, mut m, mut d): (i32, i32, i32), mut n: i32) -> (i32, i32, i32) {
    while n > 0 { d += 1; if d > month_days(y, m) { d = 1; m += 1; if m > 12 { m = 1; y += 1; } } n -= 1; }
    while n < 0 { d -= 1; if d < 1 { m -= 1; if m < 1 { m = 12; y -= 1; } d = month_days(y, m); } n += 1; }
    (y, m, d)
}
/// Weekday of a date, 0 = Sunday (Sakamoto).
fn weekday((y, m, d): (i32, i32, i32)) -> i32 {
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    (y + y / 4 - y / 100 + y / 400 + t[(m - 1) as usize] + d).rem_euclid(7)
}
fn cn_num(s: &str) -> Option<i32> {
    let digit = |c: char| "零一二三四五六七八九".chars().position(|x| x == c).map(|i| i as i32);
    let chars: Vec<char> = s.chars().collect();
    match chars.as_slice() {
        ['十'] => Some(10),
        [c] => digit(*c).or_else(|| c.to_digit(10).map(|v| v as i32)),
        ['十', c] => digit(*c).filter(|v| *v > 0).map(|v| 10 + v),
        [c, '十'] => digit(*c).filter(|v| *v > 0).map(|v| v * 10),
        [a, '十', b] => Some(digit(*a).filter(|v| *v > 0)? * 10 + digit(*b)?),
        _ => None,
    }
}

/// Cut a standalone English word (am/pm) out of `rest`, not the same letters inside "exam"/"team".
fn cut_word(rest: &mut String, word: &str) -> bool {
    let low = rest.to_lowercase();
    let mut from = 0;
    while from < low.len() {
        let Some(rel) = low[from..].find(word) else { break };
        let i = from + rel;
        if i + word.len() <= rest.len() && rest.is_char_boundary(i) && rest.is_char_boundary(i + word.len()) {
            let before_ok = rest[..i].chars().last().is_none_or(|c| !c.is_alphabetic());
            let after_ok = rest[i + word.len()..].chars().next().is_none_or(|c| !c.is_alphabetic());
            if before_ok && after_ok {
                rest.replace_range(i..i + word.len(), " ");
                return true;
            }
        }
        from = i + word.len();
    }
    false
}

/// "明天下午3点牙医" / "后天 15:30 开会" / "下周五上午十点体检" / "dentist at 3 pm tomorrow" ->
/// ((y, m, d, hh, mm), title). None when no day or no time is said (the plain reminder parser
/// keeps handling those). `today` is the local date.
pub(super) fn natural_event(input: &str, today: (i32, i32, i32)) -> Option<((i32, i32, i32, i32, i32), String)> {
    let s = input.trim();
    if s.is_empty() { return None; }
    let low = s.to_lowercase();
    let mut day: Option<(i32, i32, i32)> = None;
    let mut rest = s.to_string();
    let cut = |rest: &mut String, word: &str| {
        match rest.to_lowercase().find(word) {
            Some(i) if rest.is_char_boundary(i) && rest.is_char_boundary(i + word.len()) => { rest.replace_range(i..i + word.len(), " "); true }
            _ => false,
        }
    };
    for (word, off) in [("大后天", 3), ("大後天", 3), ("后天", 2), ("後天", 2), ("明天", 1), ("明日", 1), ("今天", 0), ("今日", 0), ("今晚", 0), ("day after tomorrow", 2), ("tomorrow", 1), ("today", 0), ("tonight", 0)] {
        if cut(&mut rest, word) { day = Some(add_days(today, off)); break; }
    }
    if day.is_none() {
        // 周X / 星期X, optionally 下/下个 (next week) — the coming such weekday, today counts as next week
        let wd = weekday(today);
        for (i, name) in ["日", "一", "二", "三", "四", "五", "六"].iter().enumerate() {
            for pre in ["下个星期", "下個星期", "下星期", "下周", "下週", "星期", "礼拜", "禮拜", "周", "週"] {
                let word = format!("{pre}{name}");
                if cut(&mut rest, &word) {
                    let mut off = (i as i32 - wd).rem_euclid(7);
                    // 下周X is that weekday of next week; a bare 周X today means next week, not today
                    if pre.starts_with('下') || off == 0 { off += 7; }
                    day = Some(add_days(today, off));
                    break;
                }
            }
            if day.is_some() { break; }
        }
    }
    let day = day?;
    // time: HH:MM, H点[半|MM分], H am/pm, with 上午/下午/晚上/中午
    let mut pm: Option<bool> = None;
    for (word, v) in [("下午", true), ("晚上", true), ("傍晚", true), ("中午", true), ("上午", false), ("早上", false), ("凌晨", false), ("pm", true), ("am", false)] {
        let hit = if word == "pm" || word == "am" { cut_word(&mut rest, word) } else { cut(&mut rest, word) };
        if hit { pm = Some(v); break; }
    }
    let _ = low;
    let chars: Vec<char> = rest.chars().collect();
    let mut time: Option<(i32, i32, usize, usize)> = None; // hh, mm, char span
    let mut i = 0;
    while i < chars.len() && time.is_none() {
        if chars[i].is_ascii_digit() {
            let mut j = i;
            while j < chars.len() && chars[j].is_ascii_digit() { j += 1; }
            let h: i32 = chars[i..j].iter().collect::<String>().parse().unwrap_or(-1);
            if j < chars.len() && (chars[j] == ':' || chars[j] == '：') {
                let mut k = j + 1;
                while k < chars.len() && chars[k].is_ascii_digit() { k += 1; }
                let m: i32 = chars[j + 1..k].iter().collect::<String>().parse().unwrap_or(-1);
                if (0..24).contains(&h) && (0..60).contains(&m) { time = Some((h, m, i, k)); }
            } else if j < chars.len() && (chars[j] == '点' || chars[j] == '點' || chars[j] == '时' || chars[j] == '時') {
                let (mut m, mut k) = (0, j + 1);
                if k < chars.len() && chars[k] == '半' { m = 30; k += 1; }
                else {
                    let mut e = k;
                    while e < chars.len() && chars[e].is_ascii_digit() { e += 1; }
                    if e > k { m = chars[k..e].iter().collect::<String>().parse().unwrap_or(0); k = e; if k < chars.len() && chars[k] == '分' { k += 1; } }
                }
                if (0..24).contains(&h) && (0..60).contains(&m) { time = Some((h, m, i, k)); }
            } else if pm.is_some() && (1..=12).contains(&h) {
                time = Some((h, 0, i, j));
            }
            i = j.max(i + 1);
        } else if "一二三四五六七八九十".contains(chars[i]) {
            // 十点 / 三点半: a Chinese hour before 点
            let mut j = i;
            while j < chars.len() && "一二三四五六七八九十".contains(chars[j]) { j += 1; }
            if j < chars.len() && (chars[j] == '点' || chars[j] == '點') {
                let word: String = chars[i..j].iter().collect();
                if let Some(h) = cn_num(&word).filter(|h| (0..24).contains(h)) {
                    let (mut m, mut k) = (0, j + 1);
                    if k < chars.len() && chars[k] == '半' { m = 30; k += 1; }
                    time = Some((h, m, i, k));
                }
            }
            i = j.max(i + 1);
        } else { i += 1; }
    }
    let (mut h, m, a, b) = time?;
    match pm {
        Some(true) if h < 12 => h += 12,
        Some(false) if h == 12 => h = 0,
        _ => {}
    }
    let title: String = chars.iter().enumerate().filter(|(n, _)| *n < a || *n >= b).map(|(_, c)| c).collect();
    // Drop a standalone "at" left by "dentist at 3 pm"; trimming the letters a/t as punctuation
    // would also eat the end of "dentist" itself.
    let punct = |c: char| "，。,.、:：-—".contains(c);
    let mut words: Vec<&str> = title.split_whitespace().collect();
    while words.first().is_some_and(|w| w.trim_matches(punct).eq_ignore_ascii_case("at")) { words.remove(0); }
    while words.last().is_some_and(|w| w.trim_matches(punct).eq_ignore_ascii_case("at")) { words.pop(); }
    let title = words.join(" ").trim_matches(punct).trim().to_string();
    if title.is_empty() { return None; }
    Some(((day.0, day.1, day.2, h, m), title))
}

/// Windows' ConsentStore: an app is using the mic/camera while LastUsedTimeStart > LastUsedTimeStop
/// (a stop of 0 means still running).
pub(super) fn in_use(start: u64, stop: u64) -> bool { start > 0 && (stop == 0 || start > stop) }

/// Waveform bar heights (0..1) from the live output peak: bars near the middle follow the peak,
/// the edges fall off, and `phase` keeps them from moving as one block.
pub(super) fn wave_bars(peak: f32, phase: f32, n: usize) -> Vec<f32> {
    (0..n).map(|i| {
        let k = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 };
        let fall = 1.0 - (k - 0.5).abs() * 1.1;
        let wob = 0.75 + 0.25 * (phase * 6.0 + i as f32 * 1.9).sin();
        (0.12 + peak.clamp(0.0, 1.0) * fall.max(0.15) * wob).clamp(0.08, 1.0)
    }).collect()
}

/// The count on a notification badge: nothing for none, capped so the pill keeps its shape.
pub(super) fn badge_text(n: usize) -> Option<String> {
    match n { 0 => None, 1..=99 => Some(n.to_string()), _ => Some("99+".into()) }
}

/// Notifications grouped by app, busiest first (ties keep first-seen order): the home panel
/// says "WeChat x3, QQ x2" instead of naming only the newest one. Empty app names are skipped.
pub(super) fn group_apps(apps: &[String]) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for app in apps.iter().map(|a| a.trim()).filter(|a| !a.is_empty()) {
        match out.iter_mut().find(|(name, _)| name == app) {
            Some((_, n)) => *n += 1,
            None => out.push((app.to_string(), 1)),
        }
    }
    out.sort_by_key(|(_, n)| std::cmp::Reverse(*n)); // stable: ties keep first-seen order
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codes_need_a_code_word_and_plausible_digits() {
        assert_eq!(extract_code("【银行】您的验证码是 654321，5分钟内有效").as_deref(), Some("654321"));
        assert_eq!(extract_code("Your verification code is 123 456.").as_deref(), Some("123456"));
        assert_eq!(extract_code("OTP: 9876").as_deref(), Some("9876"));
        assert_eq!(extract_code("快递已放到驿站，取件码在短信里"), None); // no code word
        assert_eq!(extract_code("验证码已发送到 13800138000"), None); // a phone number is not a code
        assert_eq!(extract_code("Meeting moved to 15:00 tomorrow"), None);
    }
    #[test]
    fn natural_events_in_chinese_and_english() {
        let today = (2026, 12, 28); // a Monday
        assert_eq!(natural_event("明天下午3点牙医", today), Some(((2026, 12, 29, 15, 0), "牙医".into())));
        assert_eq!(natural_event("后天 15:30 开会", today), Some(((2026, 12, 30, 15, 30), "开会".into())));
        assert_eq!(natural_event("明早上午十点半体检", today).map(|x| x.0), None); // 明早 is not a day word: no guess
        assert_eq!(natural_event("明天上午十点半体检", today), Some(((2026, 12, 29, 10, 30), "体检".into())));
        assert_eq!(natural_event("明天中午十二点吃饭", today).map(|x| x.0), Some((2026, 12, 29, 12, 0)));
        assert_eq!(natural_event("明天二十一点开会", today).map(|x| x.0), Some((2026, 12, 29, 21, 0)));
        assert_eq!(natural_event("下周五晚上8点聚餐", today), Some(((2027, 1, 8, 20, 0), "聚餐".into())));
        assert_eq!(natural_event("dentist at 3 pm tomorrow", today), Some(((2026, 12, 29, 15, 0), "dentist".into())));
        assert_eq!(natural_event("tea at 3 pm tomorrow", today), Some(((2026, 12, 29, 15, 0), "tea".into())));
        assert_eq!(natural_event("exam tomorrow 15:30", today), Some(((2026, 12, 29, 15, 30), "exam".into())));
        assert_eq!(natural_event("team lunch tomorrow 12:30", today), Some(((2026, 12, 29, 12, 30), "team lunch".into())));
        assert_eq!(natural_event("牙医", today), None);
        assert_eq!(natural_event("明天牙医", today), None); // no time said
    }
    #[test]
    fn badge_counts_are_capped_and_apps_group_busiest_first() {
        assert_eq!(badge_text(0), None);
        assert_eq!(badge_text(3).as_deref(), Some("3"));
        assert_eq!(badge_text(120).as_deref(), Some("99+"));
        let apps: Vec<String> = ["QQ", "WeChat", "QQ", "", "WeChat", "QQ", "Mail"].iter().map(|s| s.to_string()).collect();
        assert_eq!(group_apps(&apps), vec![("QQ".into(), 3), ("WeChat".into(), 2), ("Mail".into(), 1)]);
        assert!(group_apps(&[]).is_empty());
    }
    #[test]
    fn privacy_and_wave() {
        assert!(in_use(10, 0) && in_use(10, 5) && !in_use(5, 10) && !in_use(0, 0));
        let b = wave_bars(0.9, 1.0, 9);
        assert_eq!(b.len(), 9);
        assert!(b[4] > b[0] && b.iter().all(|v| (0.08..=1.0).contains(v)));
        assert!(wave_bars(0.0, 0.0, 5).iter().all(|v| *v < 0.2));
    }
}
