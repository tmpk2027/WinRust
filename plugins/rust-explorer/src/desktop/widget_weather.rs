//! Weather for the desktop widget: the same city file and Open-Meteo source as
//! the topbar pill (`topbar-weather.txt`, one city or `lat,lon`). The topbar
//! keeps its answer in its own memory only, so there is no shared cache to
//! read; this fetches on a one-shot worker at most twice an hour (only while
//! the widget is on the desktop and unfolded, driven by the desktop's existing
//! 2 s timer — no resident thread) and keeps the last answer in
//! `desktop-weather-cache.txt` beside `desktop-groups.txt`, so a restart shows
//! the last real data with its age instead of inventing a temperature.

use super::widgets::Kind;
use winrust_common::t;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Weather {
    pub city: String,
    pub temp: i32,
    pub code: i32,
    pub fetched_unix: u64,
    pub ok: bool, // the last fetch for this city succeeded
}

static STATE: Mutex<Option<Weather>> = Mutex::new(None);
static LOADED: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
static LAST_TRY: AtomicU64 = AtomicU64::new(0);
/// Bumped whenever the shown weather changes; the desktop timer repaints on it.
pub(crate) static VERSION: AtomicU64 = AtomicU64::new(0);

fn now_unix() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

fn cache_file() -> std::path::PathBuf { super::groups::groups_file().with_file_name("desktop-weather-cache.txt") }

/// The city from the topbar's file (first non-comment line), or empty.
pub(crate) fn city() -> String {
    let Some(path) = Kind::Weather.data_file() else { return String::new() };
    std::fs::read_to_string(path).unwrap_or_default()
        .lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("").to_string()
}

/// `city|unix|temp|code`. Pure.
fn parse_cache(s: &str) -> Option<Weather> {
    let f: Vec<&str> = s.trim().split('|').collect();
    if f.len() < 4 || f[0].trim().is_empty() { return None; }
    Some(Weather {
        city: f[0].trim().into(),
        fetched_unix: f[1].trim().parse().ok()?,
        temp: f[2].trim().parse().ok()?,
        code: f[3].trim().parse().ok()?,
        ok: true,
    })
}

fn load_cache_once() {
    if LOADED.swap(true, Ordering::Relaxed) { return; }
    if let Some(w) = std::fs::read_to_string(cache_file()).ok().as_deref().and_then(parse_cache) {
        *STATE.lock().unwrap() = Some(w);
    }
}

pub(crate) fn current() -> Option<Weather> {
    load_cache_once();
    STATE.lock().unwrap().clone()
}

/// Whether a fetch is due: a new city at once, a good answer after 30 minutes,
/// a failure retried after 5. Pure.
fn due(state: Option<&Weather>, city: &str, last_try: u64, now: u64) -> bool {
    if city.is_empty() { return false; }
    match state {
        Some(w) if w.city == city && w.ok => now.saturating_sub(w.fetched_unix) >= 1800,
        Some(w) if w.city == city => now.saturating_sub(last_try) >= 300,
        _ => now.saturating_sub(last_try) >= 60 || last_try == 0,
    }
}

/// Called from the desktop timer while the weather widget is shown unfolded.
pub(crate) fn maybe_fetch() {
    load_cache_once();
    let city = city();
    let now = now_unix();
    if !due(STATE.lock().unwrap().as_ref(), &city, LAST_TRY.load(Ordering::Relaxed), now) { return; }
    if BUSY.swap(true, Ordering::Relaxed) { return; }
    LAST_TRY.store(now, Ordering::Relaxed);
    std::thread::spawn(move || {
        let got = fetch_weather(&city);
        {
            let mut state = STATE.lock().unwrap();
            match got {
                Some((temp, code)) => {
                    let w = Weather { city: city.clone(), temp, code, fetched_unix: now_unix(), ok: true };
                    let _ = winrust_common::style::write_atomic_bytes(&cache_file(),
                        format!("{}|{}|{}|{}\n", w.city, w.fetched_unix, w.temp, w.code).as_bytes());
                    *state = Some(w);
                }
                // keep the last real answer, marked failed; never dress it as fresh
                None => match &mut *state {
                    Some(w) if w.city == city => w.ok = false,
                    _ => *state = Some(Weather { city: city.clone(), temp: 0, code: -1, fetched_unix: 0, ok: false }),
                },
            }
        }
        VERSION.fetch_add(1, Ordering::Relaxed);
        BUSY.store(false, Ordering::Relaxed);
    });
}

/// Icon + short word for a WMO weather code.
pub(crate) fn describe(code: i32) -> (&'static str, &'static str) {
    match code {
        0 => ("☀", t!("ясно", "clear", zh: "晴", tw: "晴")),
        1 | 2 => ("🌤", t!("переменная облачность", "partly cloudy", zh: "多云", tw: "多雲")),
        3 => ("☁", t!("пасмурно", "overcast", zh: "阴", tw: "陰")),
        45 | 48 => ("🌫", t!("туман", "fog", zh: "雾", tw: "霧")),
        51..=57 => ("🌦", t!("морось", "drizzle", zh: "毛毛雨", tw: "毛毛雨")),
        61..=67 | 80..=82 => ("🌧", t!("дождь", "rain", zh: "雨", tw: "雨")),
        71..=77 | 85 | 86 => ("🌨", t!("снег", "snow", zh: "雪", tw: "雪")),
        95..=99 => ("⛈", t!("гроза", "thunderstorm", zh: "雷阵雨", tw: "雷陣雨")),
        _ => ("☁", t!("нет данных", "no data", zh: "暂无数据", tw: "暫無資料")),
    }
}

/// City name to coordinates, then the current temperature and WMO code
/// (Open-Meteo, no key — the topbar pill's source).
fn fetch_weather(city: &str) -> Option<(i32, i32)> {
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
    Some((temp.round() as i32, json_num(&now, "weather_code").unwrap_or(-1.0) as i32))
}

/// The first `"key": number` in a JSON text. Pure.
fn json_num(json: &str, key: &str) -> Option<f64> {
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

/// One HTTPS GET as text, small answers only (WinINet, the shape the topbar uses).
fn fetch(url: &str) -> Option<String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Networking::WinInet::*;
    struct Handle(*mut std::ffi::c_void);
    impl Drop for Handle {
        fn drop(&mut self) { if !self.0.is_null() { unsafe { InternetCloseHandle(self.0) }; } }
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    unsafe {
        let net = Handle(InternetOpenW(wide("WinRust").as_ptr(), INTERNET_OPEN_TYPE_PRECONFIG, null(), null(), 0));
        if net.0.is_null() { return None; }
        let ms = 10_000u32;
        for opt in [INTERNET_OPTION_CONNECT_TIMEOUT, INTERNET_OPTION_RECEIVE_TIMEOUT] {
            InternetSetOptionW(net.0, opt, &ms as *const u32 as _, 4);
        }
        const FLAGS: u32 = INTERNET_FLAG_NO_AUTH | INTERNET_FLAG_NO_COOKIES | INTERNET_FLAG_NO_UI | INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE;
        let h = Handle(InternetOpenUrlW(net.0, wide(url).as_ptr(), null(), 0, FLAGS, 0));
        if h.0.is_null() { return None; }
        let (mut code, mut n) = (0u32, 4u32);
        if HttpQueryInfoW(h.0, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, &mut code as *mut u32 as _, &mut n, null_mut()) == 0 || code != 200 {
            return None;
        }
        let (mut out, mut buf) = (Vec::new(), vec![0u8; 16 << 10]);
        loop {
            let (mut ready, mut got) = (0u32, 0u32);
            if InternetQueryDataAvailable(h.0, &mut ready, 0, 0) == 0
                || InternetReadFile(h.0, buf.as_mut_ptr() as _, ready.min(buf.len() as u32), &mut got) == 0
            { return None; }
            if got == 0 { break; }
            out.extend_from_slice(&buf[..got as usize]);
            if out.len() > (256 << 10) { return None; }
        }
        Some(String::from_utf8_lossy(&out).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_round_trips_and_fetch_is_throttled() {
        let w = parse_cache("Shanghai|1700000000|26|61\n").unwrap();
        assert_eq!((w.city.as_str(), w.temp, w.code), ("Shanghai", 26, 61));
        assert_eq!(parse_cache("junk"), None);
        assert_eq!(parse_cache("|1|2|3"), None);
        let now = 1_700_100_000;
        assert!(!due(Some(&w), "Shanghai", 0, w.fetched_unix + 1799), "fresh answer: no fetch");
        assert!(due(Some(&w), "Shanghai", 0, w.fetched_unix + 1800), "30 minutes old: fetch");
        assert!(due(Some(&w), "Beijing", 0, now), "a new city fetches at once");
        assert!(!due(None, "", 0, now), "no city, no fetch");
        let failed = Weather { ok: false, ..w.clone() };
        assert!(!due(Some(&failed), "Shanghai", now - 299, now));
        assert!(due(Some(&failed), "Shanghai", now - 300, now), "failure retried after 5 minutes");
    }

    #[test]
    fn weather_answer_parses() {
        let json = r#"{"current":{"temperature_2m":26.4,"weather_code":61}}"#;
        assert_eq!(json_num(json, "temperature_2m"), Some(26.4));
        assert_eq!(json_num(json, "missing"), None);
        assert_eq!(describe(0).0, "☀");
        assert_eq!(describe(61).0, "🌧");
        assert_eq!(encode("San José"), "San%20Jos%C3%A9");
    }
}
