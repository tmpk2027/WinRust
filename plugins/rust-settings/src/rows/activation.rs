//! Windows activation status, read-only, in the About page's "More
//! system settings" section. The status comes from the documented WMI
//! class `SoftwareLicensingProduct` (`root\cimv2`): the installed
//! Windows product is the entry whose name starts with "Windows" and
//! that carries a partial product key, and its `LicenseStatus` is
//! 0 unlicensed, 1 licensed, 2/3/4/6 a grace period (with
//! `GracePeriodRemaining` minutes), 5 notification (Microsoft Learn
//! and several other sources agree, verified 2027-01-02). The query
//! can take seconds, so it runs on a background thread and the row
//! shows the cached answer live; until the first answer lands it
//! says it is still reading, and a failed read says unknown instead
//! of inventing a state. Activating or changing the product key
//! stays a labelled jump to Windows Settings (`ms-settings:activation`):
//! that is a credential flow Windows owns, not one value to write.

use super::*;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// One licensing product as read: name, has a partial key, status,
/// grace minutes left.
type Product = (String, bool, Option<u32>, Option<u32>);

/// The status of the installed Windows product among `products`: a
/// licensed entry wins over a leftover one, otherwise the first
/// Windows entry with a key. None: no such entry was read.
pub(crate) fn pick(products: &[Product]) -> Option<(u32, Option<u32>)> {
    let windows = products.iter().filter(|p| p.1 && p.0.starts_with("Windows"));
    let mut first = None;
    for p in windows {
        let Some(status) = p.2 else { continue };
        if status == 1 {
            return Some((status, p.3));
        }
        first.get_or_insert((status, p.3));
    }
    first
}

/// Whole days of grace left from minutes, rounded up so the last
/// partial day still shows; None when there is no grace left.
pub(crate) fn grace_days(minutes: Option<u32>) -> Option<u32> {
    match minutes {
        Some(m) if m > 0 => Some(m.div_ceil(24 * 60)),
        _ => None,
    }
}

fn status_text(status: Option<(u32, Option<u32>)>) -> String {
    match status {
        Some((1, _)) => t!("Windows активирована", "Windows is activated", zh: "Windows 已激活", tw: "Windows 已啟用", uk: "Windows активовано").into(),
        Some((0, _)) => t!("Windows не активирована", "Windows is not activated", zh: "Windows 未激活", tw: "Windows 未啟用", uk: "Windows не активовано").into(),
        Some((5, _)) => t!("Windows не активирована (режим уведомлений)", "Windows is not activated (notification mode)", zh: "Windows 未激活（通知模式）", tw: "Windows 未啟用（通知模式）", uk: "Windows не активовано (режим сповіщень)").into(),
        Some((2 | 3 | 4 | 6, grace)) => match grace_days(grace) {
            Some(days) => tf!("льготный период, осталось около {} дн.", "grace period, about {} day(s) left", zh: "宽限期，还剩约 {} 天", tw: "寬限期，還剩約 {} 天", uk: "пільговий період, лишилося близько {} дн.", days),
            None => t!("льготный период", "grace period", zh: "宽限期", tw: "寬限期", uk: "пільговий період").into(),
        },
        Some((other, _)) => tf!("состояние лицензии {}", "license state {}", zh: "许可证状态 {}", tw: "授權狀態 {}", uk: "стан ліцензії {}", other),
        None => t!("состояние активации неизвестно", "activation state unknown", zh: "激活状态未知", tw: "啟用狀態未知", uk: "стан активації невідомий").into(),
    }
}

/// Cache: when the last query finished, its answer (None: the read
/// failed or found no Windows product), and whether one is running.
static CACHE: Mutex<Option<(Instant, Option<(u32, Option<u32>)>)>> = Mutex::new(None);
static RUNNING: Mutex<bool> = Mutex::new(false);

/// The row's live value: the cached status, refreshing it in the
/// background when it is missing or older than five minutes.
pub(crate) fn live_text() -> String {
    let cached = CACHE.lock().ok().and_then(|c| *c);
    let fresh = cached.is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(300));
    if !fresh {
        let start = RUNNING.lock().map(|mut r| !std::mem::replace(&mut *r, true)).unwrap_or(false);
        if start {
            std::thread::spawn(|| {
                let answer = query();
                if let Ok(mut c) = CACHE.lock() {
                    *c = Some((Instant::now(), answer));
                }
                if let Ok(mut r) = RUNNING.lock() {
                    *r = false;
                }
            });
        }
    }
    match cached {
        Some((_, answer)) => status_text(answer),
        None => t!("чтение состояния активации…", "reading the activation state…", zh: "正在读取激活状态…", tw: "正在讀取啟用狀態…", uk: "читання стану активації…").into(),
    }
}

/// The status row plus the labelled jump for activating or changing
/// the key, which Windows Settings owns.
pub(crate) fn rows() -> Vec<Row> {
    vec![
        Row::Hint(
            Box::new(Row::Cycle(
                t!("Активация", "Activation", zh: "激活", tw: "啟用", uk: "Активація").into(),
                live_text,
                Op::Nop,
            )),
            t!("Состояние читается из службы лицензирования Windows; активация и смена ключа — в параметрах Windows.", "The state is read from the Windows licensing service; activating and changing the key stay in Windows Settings.", zh: "状态从 Windows 许可服务读取；激活和更改密钥在 Windows 设置中完成。", tw: "狀態從 Windows 授權服務讀取；啟用和變更金鑰在 Windows 設定中完成。", uk: "Стан читається зі служби ліцензування Windows; активація і зміна ключа — у параметрах Windows.").into(),
        ),
        Row::Item(
            t!("Активировать или сменить ключ продукта…", "Activate or change the product key…", zh: "激活或更改产品密钥…", tw: "啟用或變更產品金鑰…", uk: "Активувати або змінити ключ продукту…").into(),
            t!("в параметрах Windows", "in Windows Settings", zh: "在 Windows 设置中", tw: "在 Windows 設定中", uk: "у параметрах Windows").into(),
            Cmd::NativeSettings("ms-settings:activation"),
        ),
    ]
}

// --- WMI (root\cimv2, SoftwareLicensingProduct) ---

fn query() -> Option<(u32, Option<u32>)> {
    use windows::{
        Win32::System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE},
            Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
            Wmi::{IEnumWbemClassObject, IWbemClassObject, IWbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WbemLocator},
        },
        core::BSTR,
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let loc: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let svc = loc.ConnectServer(&BSTR::from(r"root\cimv2"), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None).ok()?;
        CoSetProxyBlanket(&svc, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE).ok()?;
        let e: IEnumWbemClassObject = svc
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from("SELECT Name, PartialProductKey, LicenseStatus, GracePeriodRemaining FROM SoftwareLicensingProduct"),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .ok()?;
        let mut products: Vec<Product> = Vec::new();
        loop {
            let mut objs: [Option<IWbemClassObject>; 16] = Default::default();
            let mut n = 0u32;
            let hr = e.Next(60_000, &mut objs, &mut n);
            for o in objs.iter_mut().take(n as usize).filter_map(Option::take) {
                let name = prop_string(&o, "Name").unwrap_or_default();
                let has_key = prop_string(&o, "PartialProductKey").is_some_and(|k| !k.trim().is_empty());
                products.push((name, has_key, prop_u32(&o, "LicenseStatus"), prop_u32(&o, "GracePeriodRemaining")));
            }
            if hr.is_err() {
                return None;
            }
            if n == 0 {
                return pick(&products);
            }
        }
    }
}

fn prop_string(o: &windows::Win32::System::Wmi::IWbemClassObject, name: &str) -> Option<String> {
    let mut v = windows::Win32::System::Variant::VARIANT::default();
    unsafe { o.Get(&windows::core::HSTRING::from(name), 0, &mut v, None, None).ok()?; }
    if v.vt() != windows::Win32::System::Variant::VT_BSTR {
        return None;
    }
    let s = unsafe { v.Anonymous.Anonymous.Anonymous.bstrVal.to_string() };
    (!s.is_empty()).then_some(s)
}

fn prop_u32(o: &windows::Win32::System::Wmi::IWbemClassObject, name: &str) -> Option<u32> {
    use windows::Win32::System::Variant::{VARIANT, VARIANT_NOVALUEPROP, VT_EMPTY, VT_I8, VT_NULL, VariantChangeType};
    let mut v = VARIANT::default();
    unsafe { o.Get(&windows::core::HSTRING::from(name), 0, &mut v, None, None).ok()?; }
    if matches!(v.vt(), VT_EMPTY | VT_NULL) {
        return None;
    }
    let mut out = VARIANT::default();
    unsafe {
        VariantChangeType(&mut out, &v, VARIANT_NOVALUEPROP, VT_I8).ok()?;
        u32::try_from(out.Anonymous.Anonymous.Anonymous.llVal).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::{grace_days, pick, rows, status_text};
    use crate::{Cmd, Op, Row};

    fn product(name: &str, key: bool, status: Option<u32>) -> (String, bool, Option<u32>, Option<u32>) {
        (name.into(), key, status, None)
    }

    #[test]
    fn only_the_installed_windows_product_counts() {
        // Office and keyless Windows entries never stand in for Windows.
        let products = [product("Office 16, Office16ProPlusVL_KMS_Client edition", true, Some(1)), product("Windows(R), Professional edition", false, Some(0))];
        assert_eq!(pick(&products), None);
        let products = [product("Windows(R), Professional edition", true, Some(5)), product("Office 16", true, Some(1))];
        assert_eq!(pick(&products), Some((5, None)));
    }

    #[test]
    fn a_licensed_entry_wins_over_a_leftover_one() {
        let products = [product("Windows(R), Core edition", true, Some(0)), product("Windows(R), Professional edition", true, Some(1))];
        assert_eq!(pick(&products), Some((1, None)));
        assert_eq!(pick(&[]), None);
    }

    #[test]
    fn grace_days_round_up_and_never_invent() {
        assert_eq!(grace_days(None), None);
        assert_eq!(grace_days(Some(0)), None);
        assert_eq!(grace_days(Some(1)), Some(1));
        assert_eq!(grace_days(Some(24 * 60)), Some(1));
        assert_eq!(grace_days(Some(24 * 60 + 1)), Some(2));
    }

    #[test]
    fn status_words_do_not_call_grace_activated() {
        assert_eq!(status_text(Some((1, None))), "Windows активирована");
        assert_eq!(status_text(Some((0, None))), "Windows не активирована");
        assert!(status_text(Some((2, Some(3 * 24 * 60)))).contains('3'));
        assert_eq!(status_text(None), "состояние активации неизвестно");
    }

    #[test]
    fn rows_show_the_state_and_jump_for_the_key() {
        let rows = rows();
        assert_eq!(rows.len(), 2);
        assert!(matches!(&rows[0], Row::Hint(inner, _) if matches!(**inner, Row::Cycle(_, _, Op::Nop))));
        assert!(matches!(&rows[1], Row::Item(_, _, Cmd::NativeSettings("ms-settings:activation"))));
    }
}
