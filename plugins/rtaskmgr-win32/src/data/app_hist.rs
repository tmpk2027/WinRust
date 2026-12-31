//! Per-app usage history for the last 30 days (idea only, own code: PixelR-style
//! app history). One aggregate row per app per local day, kept in
//! `%APPDATA%\rtaskmgr\app-history.csv`; older days and excess apps are pruned,
//! and the file is rewritten at most once per `WRITE_EVERY_SECS` so collecting
//! history never turns into a write-per-tick (kernel churn) loop.
//!
//! What is collected comes from counters the refresh already reads: CPU time
//! derived from the per-process CPU share, disk read/write byte deltas from
//! sysinfo, and network rx/tx only when the ETW session is on (administrator);
//! without ETW the network totals stay "unknown", never a fake zero.
use crate::store;
use std::collections::BTreeMap;

pub const KEEP_DAYS: i64 = 30;
/// Hard bound on distinct apps kept: 30 days x this many rows is the file size ceiling.
pub const MAX_APPS: usize = 400;
pub const WRITE_EVERY_SECS: u32 = 300;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Totals {
    pub cpu_ms: u64, // core-milliseconds: 100% of one core for 1 s = 1000
    pub disk_r: u64,
    pub disk_w: u64,
    pub net_rx: u64,
    pub net_tx: u64,
    pub net_known: bool, // false: ETW was off for every sample in the window
}

impl Totals {
    fn add(&mut self, o: &Totals) {
        self.cpu_ms = self.cpu_ms.saturating_add(o.cpu_ms);
        self.disk_r = self.disk_r.saturating_add(o.disk_r);
        self.disk_w = self.disk_w.saturating_add(o.disk_w);
        self.net_rx = self.net_rx.saturating_add(o.net_rx);
        self.net_tx = self.net_tx.saturating_add(o.net_tx);
        self.net_known |= o.net_known;
    }
    fn activity(&self) -> u64 {
        self.cpu_ms.saturating_add((self.disk_r + self.disk_w) / 1024).saturating_add((self.net_rx + self.net_tx) / 1024)
    }
}

/// One tick of one process, as the refresh already measured it.
pub struct Sample {
    pub key: String,  // exe path lowercased, else the process name lowercased
    pub name: String, // display name
    pub cpu_ms: u64,
    pub disk_r: u64,
    pub disk_w: u64,
    pub net: Option<(u64, u64)>, // (rx, tx) bytes; None when ETW is off
}

pub fn app_key(name: &str, exe: Option<&str>) -> String {
    exe.filter(|e| !e.is_empty()).unwrap_or(name).to_lowercase()
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn today() -> i64 {
    let (y, m, d, ..) = crate::sys::local_time();
    days_from_civil(i64::from(y), i64::from(m), i64::from(d))
}

#[derive(Default)]
pub struct AppHist {
    rows: BTreeMap<(i64, String), (String, Totals)>, // (day, key) -> (name, totals)
    dirty: bool,
    last_write: Option<u32>, // Data::secs of the last write; None = never this run
}

impl AppHist {
    pub fn load(today: i64) -> AppHist {
        let text = std::fs::read(store::dir().join("app-history.csv"))
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        let mut h = AppHist::parse(&text);
        h.prune(today);
        h.dirty = false;
        h.last_write = Some(0); // first write only after WRITE_EVERY_SECS of run time
        h
    }

    pub fn add(&mut self, day: i64, s: &Sample) {
        if s.key.is_empty() || (s.cpu_ms == 0 && s.disk_r == 0 && s.disk_w == 0 && s.net.is_none_or(|(a, b)| a + b == 0)) {
            return; // an idle process must not create rows (or dirty the file) every tick
        }
        let e = self.rows.entry((day, s.key.clone())).or_insert_with(|| (s.name.clone(), Totals::default()));
        e.0 = s.name.clone();
        e.1.add(&Totals {
            cpu_ms: s.cpu_ms,
            disk_r: s.disk_r,
            disk_w: s.disk_w,
            net_rx: s.net.map_or(0, |n| n.0),
            net_tx: s.net.map_or(0, |n| n.1),
            net_known: s.net.is_some(),
        });
        self.dirty = true;
    }

    /// Sum over the last `days` local days including `today` (production reads `totals_map`).
    #[cfg(test)]
    pub fn totals(&self, key: &str, today: i64, days: i64) -> Totals {
        let mut t = Totals::default();
        for ((day, k), (_, v)) in &self.rows {
            if k == key && *day > today - days && *day <= today {
                t.add(v);
            }
        }
        t
    }

    /// (7-day, 30-day) totals per app in one pass, for the table builders:
    /// calling `totals` per process would rescan every row per process.
    pub fn totals_map(&self, today: i64) -> std::collections::HashMap<String, (Totals, Totals)> {
        let mut m: std::collections::HashMap<String, (Totals, Totals)> = std::collections::HashMap::new();
        for ((day, k), (_, v)) in &self.rows {
            if *day <= today && *day > today - KEEP_DAYS {
                let e = m.entry(k.clone()).or_default();
                e.1.add(v);
                if *day > today - 7 {
                    e.0.add(v);
                }
            }
        }
        m
    }

    /// Drop days outside the window; if too many apps remain, drop the least
    /// active ones whole (all their days), so the file stays bounded.
    pub fn prune(&mut self, today: i64) {
        let before = self.rows.len();
        self.rows.retain(|(day, _), _| *day > today - KEEP_DAYS && *day <= today);
        let mut by_app: BTreeMap<String, u64> = BTreeMap::new();
        for ((_, k), (_, v)) in &self.rows {
            *by_app.entry(k.clone()).or_default() += v.activity();
        }
        if by_app.len() > MAX_APPS {
            let mut ranked: Vec<(String, u64)> = by_app.into_iter().collect();
            ranked.sort_by_key(|(_, a)| std::cmp::Reverse(*a));
            let keep: std::collections::HashSet<String> = ranked.into_iter().take(MAX_APPS).map(|(k, _)| k).collect();
            self.rows.retain(|(_, k), _| keep.contains(k));
        }
        if self.rows.len() != before {
            self.dirty = true;
        }
    }

    /// Write at most once per `WRITE_EVERY_SECS` of run time, and only when
    /// something changed. `secs` is the refresh clock (seconds since start),
    /// so a paused/tray cadence cannot make writes more frequent either.
    pub fn save_if_due(&mut self, secs: u32, today: i64) {
        if !self.dirty || self.last_write.is_some_and(|w| secs.saturating_sub(w) < WRITE_EVERY_SECS) {
            return;
        }
        self.prune(today);
        if store::replace(&store::dir().join("app-history.csv"), &self.render()).is_ok() {
            self.dirty = false;
            self.last_write = Some(secs);
        }
    }

    fn render(&self) -> String {
        let mut out = String::new();
        for ((day, key), (name, t)) in &self.rows {
            out += &format!("{day}|{}|{}|{}|{}|{}|{}|{}|{}\n", clean(key), clean(name), t.cpu_ms, t.disk_r, t.disk_w, t.net_rx, t.net_tx, t.net_known as u8);
        }
        out
    }

    fn parse(text: &str) -> AppHist {
        let mut h = AppHist::default();
        for line in text.lines() {
            let f: Vec<&str> = line.split('|').collect();
            let [day, key, name, cpu, dr, dw, rx, tx, known] = f[..] else { continue };
            let (Ok(day), Ok(cpu_ms), Ok(disk_r), Ok(disk_w), Ok(net_rx), Ok(net_tx)) =
                (day.parse(), cpu.parse(), dr.parse(), dw.parse(), rx.parse(), tx.parse())
            else {
                continue; // one damaged line costs that line, not the history
            };
            if key.is_empty() {
                continue;
            }
            h.rows.insert((day, key.to_string()), (name.to_string(), Totals { cpu_ms, disk_r, disk_w, net_rx, net_tx, net_known: known == "1" }));
        }
        h
    }
}

fn clean(s: &str) -> String {
    s.replace(['|', '\n', '\r'], " ")
}

/// "1.2 h" / "3.4 min" / "12 s" of core time.
pub fn fmt_cpu_time(cpu_ms: u64) -> String {
    let s = cpu_ms as f64 / 1000.0;
    if s >= 3600.0 {
        tf!("{:.1} ч", "{:.1} h", ja: "{:.1} 時間", pt: "{:.1} h", zh: "{:.1} 小时", es: "{:.1} h", de: "{:.1} Std.", fr: "{:.1} h", tr: "{:.1} sa", tw: "{:.1} 小時", uk: "{:.1} год", s / 3600.0)
    } else if s >= 60.0 {
        tf!("{:.1} мин", "{:.1} min", ja: "{:.1} 分", pt: "{:.1} min", zh: "{:.1} 分钟", es: "{:.1} min", de: "{:.1} Min.", fr: "{:.1} min", tr: "{:.1} dk", tw: "{:.1} 分鐘", uk: "{:.1} хв", s / 60.0)
    } else {
        tf!("{:.0} с", "{:.0} s", ja: "{:.0} 秒", pt: "{:.0} s", zh: "{:.0} 秒", es: "{:.0} s", de: "{:.0} s", fr: "{:.0} s", tr: "{:.0} sn", tw: "{:.0} 秒", uk: "{:.0} с", s)
    }
}

/// Bytes as MB/GB for history totals (not a rate).
pub fn fmt_bytes(b: u64) -> String {
    let mb = b as f64 / 1_048_576.0;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else if mb >= 1.0 {
        format!("{:.0} MB", mb)
    } else {
        format!("{:.0} KB", b as f64 / 1024.0)
    }
}

/// Compact one-line summary for a details cell; network shows "—" (not zero)
/// when ETW never measured it in the window.
pub fn summary(t: &Totals) -> String {
    let net = if t.net_known { fmt_bytes(t.net_rx + t.net_tx) } else { "—".into() };
    tf!("ЦП {} · диск {} · сеть {}", "CPU {} · disk {} · net {}", ja: "CPU {} · ディスク {} · ネット {}", pt: "CPU {} · disco {} · rede {}", zh: "CPU {} · 磁盘 {} · 网络 {}", es: "CPU {} · disco {} · red {}", de: "CPU {} · Datenträger {} · Netz {}", fr: "CPU {} · disque {} · réseau {}", tr: "CPU {} · disk {} · ağ {}", tw: "CPU {} · 磁碟 {} · 網路 {}", uk: "ЦП {} · диск {} · мережа {}", fmt_cpu_time(t.cpu_ms), fmt_bytes(t.disk_r + t.disk_w), net)
}

/// Full breakdown for a tooltip, with read/write and rx/tx split.
pub fn detail(days: i64, t: &Totals) -> String {
    let net = if t.net_known {
        tf!("сеть ↓{} ↑{}", "net ↓{} ↑{}", ja: "ネット ↓{} ↑{}", pt: "rede ↓{} ↑{}", zh: "网络 ↓{} ↑{}", es: "red ↓{} ↑{}", de: "Netz ↓{} ↑{}", fr: "réseau ↓{} ↑{}", tr: "ağ ↓{} ↑{}", tw: "網路 ↓{} ↑{}", uk: "мережа ↓{} ↑{}", fmt_bytes(t.net_rx), fmt_bytes(t.net_tx))
    } else {
        t!("сеть: нет данных (нужен ETW и права администратора)", "net: no data (needs ETW and administrator rights)", ja: "ネット: データなし (ETW と管理者権限が必要)", pt: "rede: sem dados (requer ETW e administrador)", zh: "网络：无数据（需要 ETW 和管理员权限）", es: "red: sin datos (requiere ETW y administrador)", de: "Netz: keine Daten (ETW und Administrator nötig)", fr: "réseau : aucune donnée (ETW et administrateur requis)", tr: "ağ: veri yok (ETW ve yönetici gerekli)", tw: "網路：無資料（需要 ETW 和系統管理員權限）", uk: "мережа: немає даних (потрібні ETW і права адміністратора)").into()
    };
    tf!("За {} дн.: ЦП {}, диск чтение {} / запись {}, {}", "Last {} days: CPU {}, disk read {} / write {}, {}", ja: "過去 {} 日: CPU {}, ディスク読み {} / 書き {}, {}", pt: "Últimos {} dias: CPU {}, disco leitura {} / escrita {}, {}", zh: "近 {} 天：CPU {}，磁盘读 {} / 写 {}，{}", es: "Últimos {} días: CPU {}, disco lectura {} / escritura {}, {}", de: "Letzte {} Tage: CPU {}, Datenträger lesen {} / schreiben {}, {}", fr: "{} derniers jours : CPU {}, disque lecture {} / écriture {}, {}", tr: "Son {} gün: CPU {}, disk okuma {} / yazma {}, {}", tw: "近 {} 天：CPU {}，磁碟讀 {} / 寫 {}，{}", uk: "За {} дн.: ЦП {}, диск читання {} / запис {}, {}", days, fmt_cpu_time(t.cpu_ms), fmt_bytes(t.disk_r), fmt_bytes(t.disk_w), net)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(key: &str, cpu_ms: u64, net: Option<(u64, u64)>) -> Sample {
        Sample { key: key.into(), name: key.into(), cpu_ms, disk_r: 10, disk_w: 20, net }
    }

    #[test]
    fn civil_days_match_known_dates() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2027, 1, 1) - days_from_civil(2026, 12, 31), 1);
        assert_eq!(days_from_civil(2024, 3, 1) - days_from_civil(2024, 2, 28), 2); // leap year
    }

    #[test]
    fn totals_cover_7_and_30_day_windows_and_net_unknown_is_not_zero() {
        let mut h = AppHist::default();
        h.add(100, &sample("a.exe", 1000, None));
        h.add(94, &sample("a.exe", 2000, Some((5, 7)))); // 7th day back from 100
        h.add(93, &sample("a.exe", 4000, None)); // outside 7, inside 30
        h.add(70, &sample("a.exe", 8000, None)); // outside 30
        h.add(100, &sample("b.exe", 16000, None));
        assert_eq!(h.totals("a.exe", 100, 7).cpu_ms, 3000);
        let t30 = h.totals("a.exe", 100, 30);
        assert_eq!((t30.cpu_ms, t30.disk_r, t30.net_rx, t30.net_tx, t30.net_known), (7000, 30, 5, 7, true));
        assert!(!h.totals("b.exe", 100, 30).net_known);
        assert!(summary(&h.totals("b.exe", 100, 30)).contains('—'));
    }

    #[test]
    fn idle_samples_create_no_rows_and_prune_bounds_days_and_apps() {
        let mut h = AppHist::default();
        h.add(100, &Sample { key: "idle.exe".into(), name: "idle".into(), cpu_ms: 0, disk_r: 0, disk_w: 0, net: None });
        assert!(h.rows.is_empty() && !h.dirty);
        for i in 0..(MAX_APPS + 5) {
            h.add(100, &sample(&format!("app{i}.exe"), i as u64 + 1, None));
        }
        h.add(60, &sample("old.exe", 999_999, None));
        h.prune(100);
        assert_eq!(h.rows.len(), MAX_APPS);
        assert_eq!(h.totals("old.exe", 100, 30).cpu_ms, 0);
        assert_eq!(h.totals("app0.exe", 100, 30).cpu_ms, 0); // least active dropped whole
    }

    #[test]
    fn render_parse_roundtrip_and_damaged_lines_are_skipped() {
        let mut h = AppHist::default();
        h.add(100, &sample(r"c:\apps\a.exe", 1234, Some((5, 7))));
        let text = h.render() + "garbage\n101|only|three\n";
        let back = AppHist::parse(&text);
        assert_eq!(back.totals(r"c:\apps\a.exe", 100, 30), h.totals(r"c:\apps\a.exe", 100, 30));
    }

    #[test]
    fn writes_are_throttled_and_only_when_dirty() {
        let mut h = AppHist::default();
        h.last_write = Some(0);
        h.add(100, &sample("a.exe", 1, None));
        h.save_if_due(WRITE_EVERY_SECS - 1, 100); // too soon: stays dirty, no write attempted
        assert!(h.dirty && h.last_write == Some(0));
    }
}
