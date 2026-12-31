//! LumaBar/Smooth-style extra pills the bar did not have yet: Gmail unread, gold
//! and silver, a Home Assistant entity, a Notion database count, and the 100+
//! local-reading catalog (`catalog.rs`). Ideas only, own code. Each is off by
//! default behind its own `topbar-widget-*.txt` switch file (no `Opt` entry, so
//! this stays clear of the paint/island/common surface work), fetches on a
//! worker, and keeps the last text or a dash on failure. Where a service needs
//! a credential the pill says so out loud ("needs setup") until the user puts
//! their own token in the pill's config file; no token is read from anywhere
//! else, and none is ever shown, logged, or sent anywhere but its own service.

mod catalog;
mod http;

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The five extra pills, in settings order: 0 Gmail, 1 metals, 2 home, 3 Notion, 4 catalog.
const NAMES: [&str; 5] = ["gmail", "metals", "home", "notion", "catalog"];
const TTL: [u64; 5] = [300, 60, 60, 300, 0]; // seconds a fetched answer is kept; the catalog is local

fn switch_file(kind: usize) -> PathBuf { crate::appdata_file(&format!("topbar-widget-{}.txt", NAMES[kind])) }
fn config_file(kind: usize) -> PathBuf { crate::appdata_file(&format!("topbar-{}.txt", NAMES[kind])) }

/// Whether the pill is switched on. Read at most once in 5 s (the bar polls
/// every second); the settings toggle writes the file, a hand edit works too.
pub(crate) fn enabled(kind: usize) -> bool {
    static LAST: Mutex<Option<(Instant, [bool; 5])>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if last.as_ref().is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(5)) {
        *last = Some((Instant::now(), std::array::from_fn(|k| {
            std::fs::read_to_string(switch_file(k)).is_ok_and(|s| s.trim() == "1")
        })));
    }
    last.as_ref().unwrap().1[kind]
}

/// The settings toggle: flip the switch file and drop the cached reading.
pub(crate) fn toggle(kind: usize) {
    let on = !enabled(kind);
    let _ = std::fs::write(switch_file(kind), if on { "1" } else { "0" });
    *CACHE.lock().unwrap() = [const { None }; 5];
    crate::widgets::poll();
}

/// `key=value` lines of a config file (`#` notes skipped); the value may hold `=`.
fn config(text: &str, key: &str) -> String {
    text.lines().map(str::trim).filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == key)
        .map_or_else(String::new, |(_, v)| v.trim().to_string())
}

fn needs_setup(icon: &str) -> String {
    format!("{icon} {}", t!("нужна настройка", "needs setup", zh: "需配置", tw: "需設定", es: "falta configurar", uk: "потрібне налаштування"))
}

/// The pill text for `kind`. The catalog reads locally; the rest answer from
/// the cache while a worker refreshes, like the weather and GitHub pills.
pub(super) fn text(kind: usize) -> String {
    // the config file at most once in 5 s per pill, like `enabled`: the bar polls
    // every second and a disk read per pill per second is idle churn for a file
    // that changes when the user edits it (the fetch TTLs are far longer)
    static CFG: Mutex<[Option<(Instant, String)>; 5]> = Mutex::new([const { None }; 5]);
    let cfg = {
        let mut cache = CFG.lock().unwrap();
        if cache[kind].as_ref().is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(5)) {
            cache[kind] = Some((Instant::now(), std::fs::read_to_string(config_file(kind)).unwrap_or_default()));
        }
        cache[kind].as_ref().unwrap().1.clone()
    };
    if kind == 4 {
        return catalog::text(&catalog::picked(&cfg));
    }
    let fingerprint = fingerprint(&cfg);
    {
        let cache = CACHE.lock().unwrap();
        if let Some((at, fp, s, ok)) = &cache[kind] && *fp == fingerprint
            && at.elapsed() < Duration::from_secs(if *ok { TTL[kind] } else { 300 }) {
            return s.clone();
        }
    }
    let want = cfg.clone();
    crate::shared::spawn_one(&BUSY[kind], move || {
        let got = fetch(kind, &want);
        let mut cache = CACHE.lock().unwrap();
        match got {
            Some(s) => cache[kind] = Some((Instant::now(), fingerprint, s, true)),
            None => match &mut cache[kind] {
                Some((at, fp, _, ok)) if *fp == fingerprint => { *at = Instant::now(); *ok = false; }
                _ => cache[kind] = Some((Instant::now(), fingerprint, failed(kind), false)),
            },
        }
    });
    CACHE.lock().unwrap()[kind].as_ref().filter(|(_, fp, _, _)| *fp == fingerprint)
        .map_or_else(|| pending(kind), |(_, _, s, _)| s.clone())
}

type Cached = Option<(Instant, u64, String, bool)>;
static CACHE: Mutex<[Cached; 5]> = Mutex::new([const { None }; 5]);
static BUSY: [std::sync::atomic::AtomicBool; 5] = [const { std::sync::atomic::AtomicBool::new(false) }; 5];

fn fingerprint(s: &str) -> u64 { // FNV-1a: a config edit must not wait out the cache
    s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

fn pending(kind: usize) -> String { format!("{} –", ["✉", "🥇", "🏠", "📝"][kind]) }
fn failed(kind: usize) -> String { format!("{} !", ["✉", "🥇", "🏠", "📝"][kind]) }

/// One fetch per pill. `None` is a failed or unconfigured service — except an
/// unconfigured one answers `needs setup` at once, which is the truth, not a
/// failure to retry quietly.
fn fetch(kind: usize, cfg: &str) -> Option<String> {
    match kind {
        0 => gmail(cfg),
        1 => metals(cfg),
        2 => home(cfg),
        _ => notion(cfg),
    }
}

/// Gmail unread count through the Gmail API. Needs the user's own OAuth access
/// token in `topbar-gmail.txt` (`token=...`); access tokens expire (about an
/// hour), and an expired one shows the failure mark, never a made-up zero.
fn gmail(cfg: &str) -> Option<String> {
    let token = config(cfg, "token");
    if token.is_empty() { return Some(needs_setup("✉")); }
    let head = format!("Authorization: Bearer {token}\r\n");
    let json = http::request("GET", "https://gmail.googleapis.com/gmail/v1/users/me/messages?q=is%3Aunread%20in%3Ainbox&maxResults=1", &head, None)?;
    Some(format!("✉ {}", super::json_number(&json, "resultSizeEstimate")? as u64))
}

/// Gold and silver spot prices (USD per troy ounce unless `currency=CNY` and
/// friends) from gold-api.com's keyless `/price` endpoint.
fn metals(cfg: &str) -> Option<String> {
    let cur = config(cfg, "currency");
    let cur = if cur.len() == 3 && cur.chars().all(|c| c.is_ascii_alphabetic()) { cur.to_ascii_uppercase() } else { "USD".into() };
    let price = |sym: &str| super::fetch_text(&format!("https://api.gold-api.com/price/{sym}/{cur}"))
        .and_then(|j| super::json_number(&j, "price"));
    Some(format!("🥇{:.0} 🥈{:.1}", price("XAU")?, price("XAG")?))
}

/// One Home Assistant entity's state. Needs `url=`, `token=` (a long-lived
/// access token) and `entity=` in `topbar-home.txt`; `label=` names the pill.
fn home(cfg: &str) -> Option<String> {
    let (url, token, entity) = (config(cfg, "url"), config(cfg, "token"), config(cfg, "entity"));
    if url.is_empty() || token.is_empty() || entity.is_empty() { return Some(needs_setup("🏠")); }
    if !entity.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) { return Some(needs_setup("🏠")); }
    let head = format!("Authorization: Bearer {token}\r\n");
    let json = http::request("GET", &format!("{}/api/states/{entity}", url.trim_end_matches('/')), &head, None)?;
    let state = json_str(&json, "state")?;
    let unit = json_str(&json, "unit_of_measurement").unwrap_or_default();
    let label = config(cfg, "label");
    let name = if label.is_empty() { entity.split('.').nth(1).unwrap_or(&entity).to_string() } else { label };
    Some(format!("🏠 {name} {state}{}", if unit.is_empty() { String::new() } else { format!(" {unit}") }))
}

/// How many pages a Notion database holds (first 100; `100+` when there are
/// more). Needs `token=` (an integration token shared with the database) and
/// `database_id=` in `topbar-notion.txt`.
fn notion(cfg: &str) -> Option<String> {
    let (token, db) = (config(cfg, "token"), config(cfg, "database_id"));
    if token.is_empty() || db.is_empty() { return Some(needs_setup("📝")); }
    if !db.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') { return Some(needs_setup("📝")); }
    let head = format!("Authorization: Bearer {token}\r\nNotion-Version: 2022-06-28\r\nContent-Type: application/json\r\n");
    let json = http::request("POST", &format!("https://api.notion.com/v1/databases/{db}/query"), &head, Some("{\"page_size\":100}"))?;
    Some(notion_count(&json))
}

fn notion_count(json: &str) -> String {
    let n = json.matches("\"object\":\"page\"").count() + json.matches("\"object\": \"page\"").count();
    if json.contains("\"has_more\":true") || json.contains("\"has_more\": true") { format!("📝 {n}+") } else { format!("📝 {n}") }
}

/// The first `"key":"value"` string in a JSON text (no escape handling: states
/// and units are plain; anything fancier shows as-is rather than wrong).
fn json_str(json: &str, key: &str) -> Option<String> {
    let rest = json.split(&format!("\"{key}\"")).nth(1)?.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Some(rest.split('"').next()?.to_string())
}

/// Clicking a pill opens its config file (made with instructions first time).
/// The templates name the keys but hold no credential; the catalog template
/// lists every id, commented, ready to uncomment.
pub(crate) fn open_file(kind: usize) {
    let path = config_file(kind);
    if !path.exists() {
        let hint = match kind {
            0 => "# Gmail unread count. Needs your own OAuth access token:\n# token=ya29....\n# Access tokens expire in about an hour; an expired one shows a failure mark.\n".to_string(),
            1 => "# Gold and silver spot prices (gold-api.com, no key needed).\n# Optional currency, USD by default:\n# currency=CNY\n".to_string(),
            2 => "# One Home Assistant entity. All three are needed:\n# url=http://homeassistant.local:8123\n# token=<long-lived access token>\n# entity=sensor.living_room_temperature\n# label=Living room\n".to_string(),
            3 => "# Notion database page count. Both are needed; share the database\n# with your integration first:\n# token=secret_...\n# database_id=0123456789abcdef0123456789abcdef\n".to_string(),
            _ => format!("# Pick up to four readings, one id per line (remove the #):\n{}\n",
                catalog::IDS.iter().map(|id| format!("# {id}")).collect::<Vec<_>>().join("\n")),
        };
        let _ = std::fs::write(&path, hint);
    }
    unsafe { crate::open(&crate::wide(&path.to_string_lossy())) };
}

/// The hover text of an extra pill: what it shows and where its click goes.
pub(super) fn tip(kind: usize) -> String {
    match kind {
        0 => t!("Gmail: непрочитанные · нажмите: файл настройки (нужен свой OAuth-токен)", "Gmail unread · click: the setup file (your own OAuth token is needed)", zh: "Gmail 未读 · 点击打开配置（需自己的 OAuth 令牌）", tw: "Gmail 未讀 · 按一下開啟設定（需自己的 OAuth 權杖）", es: "Gmail sin leer · clic: configuración (hace falta tu token OAuth)", uk: "Gmail непрочитані · натисніть: налаштування (потрібен власний OAuth-токен)").into(),
        1 => t!("Золото и серебро · нажмите: валюта", "Gold and silver · click: the currency file", zh: "金银价格 · 点击打开货币配置", tw: "金銀價格 · 按一下開啟貨幣設定", es: "Oro y plata · clic: la moneda", uk: "Золото і срібло · натисніть: валюта").into(),
        2 => t!("Умный дом (Home Assistant) · нажмите: файл настройки", "Smart home (Home Assistant) · click: the setup file", zh: "智能家居（Home Assistant）· 点击打开配置", tw: "智慧家居（Home Assistant）· 按一下開啟設定", es: "Hogar inteligente (Home Assistant) · clic: configuración", uk: "Розумний дім (Home Assistant) · натисніть: налаштування").into(),
        3 => t!("Notion: страниц в базе · нажмите: файл настройки", "Notion database pages · click: the setup file", zh: "Notion 数据库条数 · 点击打开配置", tw: "Notion 資料庫筆數 · 按一下開啟設定", es: "Notion: páginas de la base · clic: configuración", uk: "Notion: сторінок у базі · натисніть: налаштування").into(),
        _ => t!("Каталог виджетов · нажмите: выбрать показания", "Widget catalog · click: pick the readings", zh: "小部件目录 · 点击挑选要显示的项", tw: "小工具目錄 · 按一下挑選要顯示的項目", es: "Catálogo de widgets · clic: elegir lecturas", uk: "Каталог віджетів · натисніть: вибрати показники").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::{config, fetch, json_str, notion_count};

    #[test]
    fn config_reads_keys_and_skips_notes() {
        let cfg = "# token=wrong\ntoken = abc=def \nurl=http://ha:8123\n";
        assert_eq!(config(cfg, "token"), "abc=def");
        assert_eq!(config(cfg, "url"), "http://ha:8123");
        assert_eq!(config(cfg, "entity"), "");
    }

    #[test]
    fn unconfigured_services_say_so_instead_of_faking_data() {
        for kind in [0, 2, 3] {
            let s = fetch(kind, "").unwrap();
            assert!(s.contains(' ') && !s.contains('0'), "{kind}: {s}");
        }
    }

    #[test]
    fn notion_pages_are_counted_and_capped_honestly() {
        assert_eq!(notion_count(r#"{"results":[{"object":"page"},{"object":"page"}],"has_more":false}"#), "📝 2");
        assert_eq!(notion_count(r#"{"results":[{"object": "page"}],"has_more": true}"#), "📝 1+");
        assert_eq!(json_str(r#"{"state":"21.5","attributes":{"unit_of_measurement":"°C"}}"#, "state").as_deref(), Some("21.5"));
    }
}
