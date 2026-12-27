//! Solis-inspired life widgets: weather, to-do count and day progress. Each is off by default and
//! reads only its own small file (weather also asks Open-Meteo, on a worker, at most twice an hour);
//! a failure keeps the last text or a dash, never the bar. Ideas only: no Solis code (GPL-3.0).

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub(super) fn weather_file() -> PathBuf { crate::appdata_file("topbar-weather.txt") }
pub(super) fn todo_file() -> PathBuf { crate::appdata_file("topbar-todo.txt") }

/// The sun by day, the moon by night, and how much of the day is gone: "☀ 62%".
pub(super) fn day_text() -> String {
    let t = unsafe { crate::display_now() };
    let (icon, pct) = day_progress(t.wHour, t.wMinute);
    format!("{icon} {pct}%")
}

fn day_progress(hour: u16, minute: u16) -> (&'static str, u32) {
    let mins = (hour.min(23) as u32) * 60 + minute.min(59) as u32;
    (if (6..18).contains(&hour) { "☀" } else { "🌙" }, mins * 100 / 1440)
}

/// Open items in the to-do file: a line each; blank lines, `#` notes and done lines
/// (`[x]`, `✓`, `done:`) do not count. Read at most once in 5 s (the bar polls every second).
pub(super) fn todo_text() -> String {
    static LAST: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((at, s)) = &*last && at.elapsed() < Duration::from_secs(5) {
        return s.clone();
    }
    let n = count_todo(&std::fs::read_to_string(todo_file()).unwrap_or_default());
    let s = if n > 99 { "☑ 99+".into() } else { format!("☑ {n}") };
    *last = Some((Instant::now(), s.clone()));
    s
}

fn count_todo(s: &str) -> usize {
    s.lines().map(str::trim).filter(|l| {
        !l.is_empty() && !l.starts_with('#') && !l.starts_with("[x]") && !l.starts_with("[X]")
            && !l.starts_with('✓') && !l.to_ascii_lowercase().starts_with("done:")
    }).count()
}

/// The weather pill: "☀ 26°" for the city (or `lat,lon`) in `topbar-weather.txt`. The fetch runs on
/// a worker and the answer is kept 30 minutes; until the first one lands, or without a city, a dash.
pub(super) fn weather_text() -> String {
    static LAST: Mutex<Option<(Instant, String, String)>> = Mutex::new(None); // (when, city, text)
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let city = std::fs::read_to_string(weather_file()).unwrap_or_default()
        .lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("").to_string();
    if city.is_empty() {
        return "☁ –".into();
    }
    {
        let last = LAST.lock().unwrap();
        if let Some((at, c, s)) = &*last && *c == city && at.elapsed() < Duration::from_secs(1800) {
            return s.clone();
        }
    }
    let want = city.clone();
    crate::shared::spawn_one(&BUSY, move || {
        if let Some(s) = fetch_weather(&want) {
            *LAST.lock().unwrap() = Some((Instant::now(), want, s));
        } else {
            // keep the old text, but do not retry every second while the network is down
            let mut last = LAST.lock().unwrap();
            match &mut *last {
                Some((at, c, _)) if *c == want => *at = Instant::now(),
                _ => *last = Some((Instant::now(), want, "☁ –".into())),
            }
        }
    });
    LAST.lock().unwrap().as_ref().filter(|(_, c, _)| *c == city).map_or_else(|| "☁ –".into(), |(_, _, s)| s.clone())
}

/// City name to coordinates, then the current temperature and WMO weather code (Open-Meteo, no key).
fn fetch_weather(city: &str) -> Option<String> {
    let (lat, lon) = match city.split_once(',') {
        Some((a, b)) if a.trim().parse::<f64>().is_ok() && b.trim().parse::<f64>().is_ok() => {
            (a.trim().parse().ok()?, b.trim().parse().ok()?)
        }
        _ => {
            let geo = fetch(&format!("https://geocoding-api.open-meteo.com/v1/search?name={}&count=1", encode(city)))?;
            (json_num(&geo, "latitude")?, json_num(&geo, "longitude")?)
        }
    };
    let now = fetch(&format!("https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,weather_code"))?;
    let temp = json_num(&now, "temperature_2m")?;
    let code = json_num(&now, "weather_code").unwrap_or(-1.0) as i32;
    Some(format!("{} {}°", weather_icon(code), temp.round() as i32))
}

fn weather_icon(code: i32) -> &'static str {
    match code {
        0 => "☀",
        1 | 2 => "🌤",
        3 => "☁",
        45 | 48 => "🌫",
        51..=67 | 80..=82 => "🌧",
        71..=77 | 85 | 86 => "🌨",
        95..=99 => "⛈",
        _ => "☁",
    }
}

/// The first `"key": number` in a JSON text.
pub(crate) fn json_num(json: &str, key: &str) -> Option<f64> {
    let rest = json.split(&format!("\"{key}\"")).nth(1)?.trim_start().strip_prefix(':')?.trim_start();
    let end = rest.find(|c: char| !(c.is_ascii_digit() || matches!(c, '-' | '.' | 'e' | 'E' | '+'))).unwrap_or(rest.len());
    rest[..end].parse().ok()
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

/// One HTTPS GET as text, small answers only (the same WinINet shape as wintools' translate).
pub(crate) fn fetch(url: &str) -> Option<String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Networking::WinInet::*;
    struct Handle(*mut std::ffi::c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { InternetCloseHandle(self.0) };
            }
        }
    }
    unsafe {
        let net = Handle(InternetOpenW(crate::wide("WinRust").as_ptr(), INTERNET_OPEN_TYPE_PRECONFIG, null(), null(), 0));
        if net.0.is_null() {
            return None;
        }
        let ms = 10_000u32;
        for opt in [INTERNET_OPTION_CONNECT_TIMEOUT, INTERNET_OPTION_RECEIVE_TIMEOUT] {
            InternetSetOptionW(net.0, opt, &ms as *const u32 as _, 4);
        }
        const FLAGS: u32 = INTERNET_FLAG_NO_AUTH | INTERNET_FLAG_NO_COOKIES | INTERNET_FLAG_NO_UI | INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE;
        let h = Handle(InternetOpenUrlW(net.0, crate::wide(url).as_ptr(), null(), 0, FLAGS, 0));
        if h.0.is_null() {
            return None;
        }
        let (mut code, mut n) = (0u32, 4u32);
        if HttpQueryInfoW(h.0, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, &mut code as *mut u32 as _, &mut n, null_mut()) == 0 || code != 200 {
            return None;
        }
        let (mut out, mut buf) = (Vec::new(), vec![0u8; 16 << 10]);
        loop {
            let (mut ready, mut got) = (0u32, 0u32);
            if InternetQueryDataAvailable(h.0, &mut ready, 0, 0) == 0
                || InternetReadFile(h.0, buf.as_mut_ptr() as _, ready.min(buf.len() as u32), &mut got) == 0
            {
                return None;
            }
            if got == 0 {
                break;
            }
            out.extend_from_slice(&buf[..got as usize]);
            if out.len() > (256 << 10) {
                return None;
            }
        }
        Some(String::from_utf8_lossy(&out).into_owned())
    }
}

/// Clicking the weather or to-do pill opens its file (made with a hint first time), so setting the
/// city or writing tasks needs no hunting through AppData.
pub(crate) fn open_life_file(weather: bool) {
    let (path, hint) = if weather {
        (weather_file(), "# One city name (or lat,lon) on its own line, e.g.:\n# Shanghai\n")
    } else {
        (todo_file(), "# One task per line. Done: [x] task / ✓ task\n")
    };
    if !path.exists() {
        let _ = std::fs::write(&path, hint);
    }
    unsafe { crate::open(&crate::wide(&path.to_string_lossy())) };
}

#[cfg(test)]
mod tests {
    use super::{count_todo, day_progress, encode, json_num, weather_icon};

    #[test]
    fn day_progress_runs_sun_to_moon() {
        assert_eq!(day_progress(0, 0), ("🌙", 0));
        assert_eq!(day_progress(12, 0), ("☀", 50));
        assert_eq!(day_progress(18, 0), ("🌙", 75));
        assert_eq!(day_progress(23, 59).1, 99);
    }

    #[test]
    fn todo_counts_only_open_lines() {
        assert_eq!(count_todo("buy milk\n\n# note\n[x] done thing\n✓ also done\ndone: third\ncall mum\n"), 2);
        assert_eq!(count_todo(""), 0);
    }

    #[test]
    fn weather_answer_parses() {
        let json = r#"{"current":{"temperature_2m":26.4,"weather_code":61}}"#;
        assert_eq!(json_num(json, "temperature_2m"), Some(26.4));
        assert_eq!(json_num(json, "weather_code"), Some(61.0));
        assert_eq!(json_num(json, "missing"), None);
        assert_eq!(weather_icon(0), "☀");
        assert_eq!(weather_icon(61), "🌧");
        assert_eq!(weather_icon(999), "☁");
        assert_eq!(encode("San José"), "San%20Jos%C3%A9");
    }
}
