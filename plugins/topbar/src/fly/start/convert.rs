//! Unit and currency conversion in Start search (Solis-style, own code): `5 km to mi`, `72 f to c`,
//! `100 usd to cny`, `100美元换人民币`. Units are exact; currency rates come from frankfurter.app,
//! fetched on a worker and cached in `topbar-rates.txt` for 12 hours (stale rates still answer).

use std::collections::HashMap;

/// (names, factor to the base unit) by family; temperature is handled apart.
const UNITS: &[(&[&str], f64)] = &[
    // length, base metre
    (&["m", "metre", "metres", "meter", "meters", "米"], 1.0),
    (&["km", "公里", "千米"], 1000.0),
    (&["cm", "厘米"], 0.01),
    (&["mm", "毫米"], 0.001),
    (&["mi", "mile", "miles", "英里"], 1609.344),
    (&["ft", "feet", "foot", "英尺"], 0.3048),
    (&["in", "inch", "inches", "英寸"], 0.0254),
    (&["yd", "yard", "yards", "码"], 0.9144),
    // mass, base kilogram
    (&["kg", "公斤", "千克"], 1.0),
    (&["g", "克"], 0.001),
    (&["lb", "lbs", "pound", "pounds", "磅"], 0.45359237),
    (&["oz", "ounce", "ounces", "盎司"], 0.028349523125),
    (&["斤"], 0.5),
    (&["t", "tonne", "tonnes", "吨"], 1000.0),
    // data, base byte
    (&["b", "byte", "bytes", "字节"], 1.0),
    (&["kb"], 1024.0),
    (&["mb"], 1024.0 * 1024.0),
    (&["gb"], 1024.0 * 1024.0 * 1024.0),
    (&["tb"], 1024.0 * 1024.0 * 1024.0 * 1024.0),
    // time, base second
    (&["s", "sec", "second", "seconds", "秒"], 1.0),
    (&["min", "minute", "minutes", "分钟"], 60.0),
    (&["h", "hr", "hour", "hours", "小时"], 3600.0),
    (&["d", "day", "days", "天"], 86400.0),
];

const FAMILIES: &[std::ops::Range<usize>] = &[0..8, 8..14, 14..19, 19..23];

const CURRENCIES: &[(&[&str], &str)] = &[
    (&["usd", "美元", "美金", "$"], "USD"),
    (&["cny", "rmb", "人民币", "元"], "CNY"),
    (&["eur", "欧元", "€"], "EUR"),
    (&["jpy", "日元", "日币"], "JPY"),
    (&["gbp", "英镑", "£"], "GBP"),
    (&["hkd", "港币", "港元"], "HKD"),
    (&["krw", "韩元"], "KRW"),
    (&["twd", "台币", "新台币"], "TWD"),
    (&["rub", "卢布"], "RUB"),
    (&["inr", "卢比"], "INR"),
    (&["aud", "澳元"], "AUD"),
    (&["cad", "加元"], "CAD"),
    (&["chf", "瑞郎"], "CHF"),
];

fn unit(name: &str) -> Option<(usize, f64)> {
    let name = name.to_ascii_lowercase();
    UNITS.iter().enumerate().find(|(_, (names, _))| names.contains(&name.as_str()))
        .map(|(i, (_, f))| (FAMILIES.iter().position(|r| r.contains(&i)).unwrap_or(usize::MAX), *f))
}

fn currency(name: &str) -> Option<&'static str> {
    let name = name.to_ascii_lowercase();
    CURRENCIES.iter().find(|(names, _)| names.contains(&name.as_str())).map(|(_, code)| *code)
}

fn is_temp(name: &str) -> Option<bool> {
    // Some(true) = Celsius, Some(false) = Fahrenheit
    match name.to_ascii_lowercase().as_str() {
        "c" | "°c" | "摄氏" | "摄氏度" => Some(true),
        "f" | "°f" | "华氏" | "华氏度" => Some(false),
        _ => None,
    }
}

/// `100 usd to cny` split into (amount, from, to); also `100美元换人民币`, `5km in mi`.
fn split(q: &str) -> Option<(f64, String, String)> {
    let q = q.trim().trim_start_matches("convert ").trim_start_matches("换算 ").trim();
    let (amount, rest) = {
        let end = q.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | '-')))?;
        if end == 0 {
            return None;
        }
        (q[..end].replace(',', ".").parse::<f64>().ok()?, q[end..].trim())
    };
    for sep in [" to ", " in ", "换成", "换", "转", "->", "→", "="] {
        if let Some((from, to)) = rest.split_once(sep) {
            let (from, to) = (from.trim(), to.trim());
            if !from.is_empty() && !to.is_empty() && !to.contains(char::is_whitespace) {
                return Some((amount, from.to_string(), to.to_string()));
            }
        }
    }
    None
}

/// The converted value and the target's display name; None when the query is not a conversion.
/// Currency without cached rates yet answers Err(target code) so the row can say it is fetching.
pub(super) fn convert(q: &str) -> Option<Result<(f64, String), String>> {
    let (amount, from, to) = split(q)?;
    if !amount.is_finite() {
        return None;
    }
    if let (Some(fc), Some(tc)) = (is_temp(&from), is_temp(&to)) {
        let c = if fc { amount } else { (amount - 32.0) * 5.0 / 9.0 };
        let v = if tc { c } else { c * 9.0 / 5.0 + 32.0 };
        return Some(Ok((v, if tc { "°C".into() } else { "°F".into() })));
    }
    if let (Some((ff, fv)), Some((tf, tv))) = (unit(&from), unit(&to)) {
        return (ff == tf).then(|| Ok((amount * fv / tv, to.to_ascii_lowercase())));
    }
    if let (Some(fc), Some(tc)) = (currency(&from), currency(&to)) {
        let rates = rates();
        return Some(match (rates.get(fc), rates.get(tc)) {
            (Some(&f), Some(&t)) if f > 0.0 => Ok((amount / f * t, tc.into())),
            _ => Err(tc.into()),
        });
    }
    None
}

fn rates_file() -> std::path::PathBuf {
    crate::appdata_file("topbar-rates.txt")
}

/// Rates per 1 USD (USD itself is 1), from the cache file; a stale or missing cache kicks a
/// background refresh and answers with whatever it has.
fn rates() -> HashMap<String, f64> {
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let text = std::fs::read_to_string(rates_file()).unwrap_or_default();
    let mut out: HashMap<String, f64> = text.lines().filter_map(|l| l.split_once('='))
        .filter_map(|(k, v)| Some((k.trim().to_string(), v.trim().parse().ok()?))).collect();
    out.insert("USD".into(), 1.0);
    let fresh = std::fs::metadata(rates_file()).and_then(|m| m.modified()).ok()
        .and_then(|t| t.elapsed().ok()).is_some_and(|age| age < std::time::Duration::from_secs(12 * 3600));
    if !fresh {
        crate::shared::spawn_one(&BUSY, || {
            let codes: Vec<&str> = CURRENCIES.iter().map(|(_, c)| *c).filter(|c| *c != "USD").collect();
            let url = format!("https://api.frankfurter.app/latest?from=USD&to={}", codes.join(","));
            if let Some(json) = crate::widgets::fetch_text(&url) {
                let lines: Vec<String> = codes.iter()
                    .filter_map(|c| crate::widgets::json_number(&json, c).map(|v| format!("{c}={v}"))).collect();
                if lines.len() >= codes.len() / 2 {
                    let _ = std::fs::write(rates_file(), lines.join("\n"));
                }
            }
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{convert, split};

    #[test]
    fn splits_amount_from_and_to() {
        assert_eq!(split("100 usd to cny"), Some((100.0, "usd".into(), "cny".into())));
        assert_eq!(split("5km in mi"), Some((5.0, "km".into(), "mi".into())));
        assert_eq!(split("100美元换人民币"), Some((100.0, "美元".into(), "人民币".into())));
        assert_eq!(split("chrome"), None);
        assert_eq!(split("100 usd"), None);
    }

    #[test]
    fn units_and_temperature_are_exact() {
        let (v, name) = convert("5 km to mi").unwrap().unwrap();
        assert!((v - 3.10685596).abs() < 1e-6 && name == "mi");
        let (v, name) = convert("72 f to c").unwrap().unwrap();
        assert!((v - 22.2222).abs() < 0.001 && name == "°C");
        assert_eq!(convert("1 斤 to kg").unwrap().unwrap().0, 0.5);
        assert!(convert("5 km to kg").is_none(), "different families do not convert");
        assert!(convert("5 blargh to mi").is_none());
    }
}
