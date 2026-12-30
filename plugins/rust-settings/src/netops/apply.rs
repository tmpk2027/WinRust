//! The doing half of the adapter actions (`super`): the elevated `--net` helper, netsh with fixed argument
//! arrays (the way the Security page starts Defender's MpCmdRun: a system tool by its full System32 path,
//! no shell, no string run as a command), the Network List Manager category, and the two calls a signed-in
//! user may make alone (DHCP renew, DNS cache flush). Each action reads the adapter back before it
//! reports success, so a click never claims what Windows did not do.

use super::{Action, DNS, Op, encode_cli, parse_cli};
use crate::net;
use std::time::Duration;
use windows_sys::Win32::NetworkManagement::IpHelper::*;

/// Entry point for the elevated helper: `rust-settings.exe --net ...`.
/// Exit code: 0 done and verified, 1 refused/failed, 2 invalid arguments.
pub(crate) fn run_cli(args: &[String]) -> i32 {
    let Some(act) = parse_cli(args) else { return 2 };
    if apply(&act) { 0 } else { 1 }
}

/// Does the action and verifies it by reading the adapter back. The card must still be the one the row was
/// built for (same GUID, same name), so a stale row or a renamed card fails instead of acting on another.
pub(crate) fn apply(act: &Action) -> bool {
    let Some(cur) = net::adapters().into_iter().find(|a| a.guid.eq_ignore_ascii_case(&act.guid)) else { return false };
    if cur.name != act.name {
        return false;
    }
    let plan = netsh_plan(act, &act.name);
    if !plan.is_empty() {
        for (args, must) in &plan {
            let argv: Vec<&str> = args.iter().map(String::as_str).collect();
            if !netsh(&argv) && *must {
                return false; // a best-effort step (IPv6 DNS, the secondary DNS) may fail without failing the action
            }
        }
        return verify(act);
    }
    match act.op {
        Op::Flush => flush_dns(),
        Op::Renew => renew(cur.index) == 0,
        Op::Private(on) => set_category(act, on),
        _ => false, // every other op has a netsh plan above
    }
}

/// The netsh commands of an action as (argument array, must succeed) steps, in order: pure, so the exact
/// commands are unit-tested. Empty for the actions that are not netsh (renew, flush, category).
fn netsh_plan(act: &Action, adapter: &str) -> Vec<(Vec<String>, bool)> {
    let op = act.op;
    let name = format!("name={adapter}");
    let step = |args: &[&str], must: bool| (args.iter().map(|a| a.to_string()).collect::<Vec<_>>(), must);
    match op {
        Op::Enable(on) => vec![step(&["interface", "set", "interface", &name, if on { "admin=enabled" } else { "admin=disabled" }], true)],
        Op::IpAuto => vec![step(&["interface", "ipv4", "set", "address", &name, "source=dhcp"], true)],
        // IPv6 back to automatic too, best effort: a card with IPv6 off refuses it, and that is fine
        Op::DnsAuto => vec![
            step(&["interface", "ipv4", "set", "dnsservers", &name, "source=dhcp"], true),
            step(&["interface", "ipv6", "set", "dnsservers", &name, "source=dhcp"], false),
        ],
        Op::Dns(i) => {
            let (primary, secondary) = DNS[i];
            vec![
                step(&["interface", "ipv4", "set", "dnsservers", &name, "source=static", &format!("address={primary}"), "register=primary", "validate=no"], true),
                step(&["interface", "ipv4", "add", "dnsservers", &name, &format!("address={secondary}"), "index=2", "validate=no"], false),
            ]
        }
        Op::Manual => {
            let Some(m) = &act.manual else { return vec![] };
            let mut steps = vec![];
            let mut addr = vec!["interface".into(), "ipv4".into(), "set".into(), "address".into(), name.clone(), "source=static".into(), format!("address={}", m.ip), format!("mask={}", m.mask())];
            if let Some(gw) = m.gateway {
                addr.push(format!("gateway={gw}"));
                addr.push("gwmetric=1".into());
            }
            steps.push((addr, true));
            if m.dns.is_empty() {
                // no DNS typed: back to automatic, so a stale manual DNS does not outlive the setup
                steps.push((vec!["interface".into(), "ipv4".into(), "set".into(), "dnsservers".into(), name.clone(), "source=dhcp".into()], true));
            } else {
                steps.push((vec!["interface".into(), "ipv4".into(), "set".into(), "dnsservers".into(), name.clone(), "source=static".into(), format!("address={}", m.dns[0]), "register=primary".into(), "validate=no".into()], true));
                if let Some(second) = m.dns.get(1) {
                    steps.push((vec!["interface".into(), "ipv4".into(), "add".into(), "dnsservers".into(), name, format!("address={second}"), "index=2".into(), "validate=no".into()], false));
                }
            }
            steps
        }
        Op::Renew | Op::Flush | Op::Private(_) => vec![],
    }
}

/// Reads the card back after its netsh steps: the state Windows reports must be the state asked for.
fn verify(act: &Action) -> bool {
    match act.op {
        Op::Enable(on) => wait_until(|| card(act).is_some_and(|a| a.disabled == !on)),
        Op::IpAuto => wait_until(|| card(act).is_some_and(|a| a.dhcp)),
        Op::DnsAuto => wait_until(|| dns_configured(act).is_empty()),
        Op::Dns(i) => wait_until(|| dns_configured(act).split([',', ' ']).any(|d| d == DNS[i].0)),
        Op::Manual => match &act.manual {
            Some(m) => wait_until(|| {
                card(act).is_some_and(|a| {
                    !a.dhcp
                        && a.ipv4.iter().any(|(ip, p)| *ip == m.ip && *p == m.prefix)
                        && m.gateway.is_none_or(|gw| a.gateway.iter().any(|g| g == &gw.to_string()))
                        && (m.dns.is_empty() || dns_configured(act).split([',', ' ']).any(|d| d == m.dns[0].to_string()))
                })
            }),
            None => false,
        },
        Op::Renew | Op::Flush | Op::Private(_) => false,
    }
}

fn card(act: &Action) -> Option<net::Adapter> {
    net::adapters().into_iter().find(|a| a.guid.eq_ignore_ascii_case(&act.guid))
}

/// The DNS servers set by hand on the card (the registry `NameServer`), empty when they come from DHCP:
/// what netsh writes, so it verifies a DNS change even while the card is unplugged.
fn dns_configured(act: &Action) -> String {
    let key = format!(r"HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\{}", act.guid);
    winrust_common::reg::get_text(&key, "NameServer").unwrap_or_default()
}

/// Polls `done` for up to about four seconds: enabling a card or taking a DHCP lease is not instant.
fn wait_until(mut done: impl FnMut() -> bool) -> bool {
    for _ in 0..10 {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    done()
}

/// netsh.exe by its full System32 path with a fixed argument array, hidden, waited for: its exit code.
fn netsh(args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new(winrust_common::launch::system_program("netsh.exe"))
        .args(args)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Asks DHCP for a fresh lease on interface `index` (IpRenewAddress over the map GetInterfaceInfo gives,
/// whose name is the `\DEVICE\TCPIP_{GUID}` form the call wants). The Windows error code, 0 = renewed.
pub(crate) fn renew(index: u32) -> u32 {
    unsafe {
        let mut n = 0u32;
        GetInterfaceInfo(std::ptr::null_mut(), &mut n);
        if n == 0 {
            return 1;
        }
        let mut buf: Vec<u64> = vec![0; n as usize / 8 + 1]; // u64 words: the structure needs 8-byte alignment
        let rc = GetInterfaceInfo(buf.as_mut_ptr() as *mut IP_INTERFACE_INFO, &mut n);
        if rc != 0 {
            return rc;
        }
        let info = &*(buf.as_ptr() as *const IP_INTERFACE_INFO);
        let maps = std::slice::from_raw_parts(info.Adapter.as_ptr(), info.NumAdapters.max(0) as usize);
        match maps.iter().find(|m| m.Index == index) {
            Some(map) => IpRenewAddress(map),
            None => 1168, // ERROR_NOT_FOUND: no such interface any more
        }
    }
}

#[link(name = "dnsapi")]
unsafe extern "system" {
    /// DnsFlushResolverCache (dnsapi.h, documented): clears the DNS client resolver cache.
    fn DnsFlushResolverCache() -> i32;
}

pub(crate) fn flush_dns() -> bool {
    unsafe { DnsFlushResolverCache() != 0 }
}

/// Private/public through the Network List Manager (the same source the category is read from), verified
/// by reading it back. A domain-authenticated network is refused: Windows owns that category.
fn set_category(act: &Action, private: bool) -> bool {
    use windows::Win32::{Networking::NetworkListManager::*, System::Com::*};
    let Some(id) = guid_of(&act.guid) else { return false };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(nlm) = CoCreateInstance::<_, INetworkListManager>(&NetworkListManager, None, CLSCTX_ALL) else { return false };
        let Ok(conns) = nlm.GetNetworkConnections() else { return false };
        loop {
            let mut one = [None];
            let mut n = 0u32;
            if conns.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                return false;
            }
            let Some(c) = one[0].take() else { return false };
            if c.GetAdapterId().ok() != Some(id) {
                continue;
            }
            let Ok(network) = c.GetNetwork() else { return false };
            let want = if private { NLM_NETWORK_CATEGORY_PRIVATE } else { NLM_NETWORK_CATEGORY_PUBLIC };
            if network.GetCategory().ok() == Some(NLM_NETWORK_CATEGORY_DOMAIN_AUTHENTICATED) {
                return false;
            }
            return network.SetCategory(want).is_ok() && network.GetCategory().ok() == Some(want);
        }
    }
}

/// "{GUID}" as an adapter is named, parsed.
fn guid_of(name: &str) -> Option<windows::core::GUID> {
    let h = name.trim_matches(|c| c == '{' || c == '}').replace('-', "");
    u128::from_str_radix(&h, 16).ok().filter(|_| h.len() == 32).map(windows::core::GUID::from_u128)
}

/// True when this process runs with an elevated administrator token (the bar starts settings elevated,
/// so often no prompt is needed at all).
pub(crate) fn is_admin() -> bool {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    unsafe {
        let mut tok: windows_sys::Win32::Foundation::HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 {
            return false;
        }
        let (mut elev, mut len) = (TOKEN_ELEVATION { TokenIsElevated: 0 }, 0u32);
        let ok = GetTokenInformation(tok, TokenElevation, &mut elev as *mut _ as *mut std::ffi::c_void, size_of::<TOKEN_ELEVATION>() as u32, &mut len) != 0;
        CloseHandle(tok);
        ok && elev.TokenIsElevated != 0
    }
}

/// Runs `rust-settings.exe --net ...` elevated through one UAC prompt and waits for it.
/// None when the user cancelled the prompt, Some(done and verified) otherwise.
pub(crate) fn elevated(act: &Action) -> Option<bool> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError},
        System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
        UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
    };
    let me = std::env::current_exe().ok()?;
    let args = encode_cli(act).iter().map(|a| quote_win_arg(a)).collect::<Vec<_>>().join(" ");
    let (verb, exe, params) = (crate::sys::wide("runas"), crate::sys::wide(&me.to_string_lossy()), crate::sys::wide(&args));
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    (info.lpVerb, info.lpFile, info.lpParameters) = (verb.as_ptr(), exe.as_ptr(), params.as_ptr());
    unsafe {
        if ShellExecuteExW(&mut info) == 0 {
            return (GetLastError() != ERROR_CANCELLED).then_some(false);
        }
        if info.hProcess.is_null() {
            return Some(false);
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        Some(code == 0)
    }
}

/// Quotes one argument for Windows `CommandLineToArgvW` (escapes backslashes before quotes and the end).
fn quote_win_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| matches!(c, ' ' | '\t' | '"' | '\n' | '\r')) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut bs = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => bs += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', bs * 2 + 1));
                out.push('"');
                bs = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', bs));
                out.push(ch);
                bs = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', bs * 2));
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::super::{Action, Op, manual};
    use super::{netsh_plan, quote_win_arg};

    #[test]
    fn quote_win_arg_handles_spaces_quotes_and_trailing_backslashes() {
        assert_eq!(quote_win_arg("enable"), "enable");
        assert_eq!(quote_win_arg("Wi-Fi 2"), "\"Wi-Fi 2\"");
        assert_eq!(quote_win_arg(r"C:\Program Files\"), r#""C:\Program Files\\""#);
        assert_eq!(quote_win_arg(r#"a\"b"#), r#""a\\\"b""#);
    }

    fn plan(op: Op) -> Vec<(Vec<String>, bool)> {
        let act = Action { op, name: "Wi-Fi 2".into(), guid: "{12345678-9ABC-DEF0-1234-56789ABCDEF0}".into(), index: 7, manual: None };
        netsh_plan(&act, "Wi-Fi 2")
    }

    fn args(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn enable_and_disable_are_one_must_succeed_netsh_step() {
        assert_eq!(plan(Op::Enable(true)), vec![(args(&["interface", "set", "interface", "name=Wi-Fi 2", "admin=enabled"]), true)]);
        assert_eq!(plan(Op::Enable(false)), vec![(args(&["interface", "set", "interface", "name=Wi-Fi 2", "admin=disabled"]), true)]);
    }

    #[test]
    fn ip_auto_is_dhcp_and_dns_auto_resets_v4_then_v6_best_effort() {
        assert_eq!(plan(Op::IpAuto), vec![(args(&["interface", "ipv4", "set", "address", "name=Wi-Fi 2", "source=dhcp"]), true)]);
        assert_eq!(
            plan(Op::DnsAuto),
            vec![
                (args(&["interface", "ipv4", "set", "dnsservers", "name=Wi-Fi 2", "source=dhcp"]), true),
                (args(&["interface", "ipv6", "set", "dnsservers", "name=Wi-Fi 2", "source=dhcp"]), false),
            ]
        );
    }

    #[test]
    fn each_public_dns_sets_its_primary_then_adds_its_secondary() {
        for (op, primary, secondary) in [(Op::Dns(0), "223.5.5.5", "223.6.6.6"), (Op::Dns(1), "114.114.114.114", "114.114.115.115"), (Op::Dns(2), "8.8.8.8", "8.8.4.4")] {
            assert_eq!(
                plan(op),
                vec![
                    (args(&["interface", "ipv4", "set", "dnsservers", "name=Wi-Fi 2", "source=static", &format!("address={primary}"), "register=primary", "validate=no"]), true),
                    (args(&["interface", "ipv4", "add", "dnsservers", "name=Wi-Fi 2", &format!("address={secondary}"), "index=2", "validate=no"]), false),
                ],
                "{op:?}"
            );
        }
    }

    #[test]
    fn manual_ip_sets_address_gateway_and_dns() {
        let mut act = Action { op: Op::Manual, name: "Wi-Fi 2".into(), guid: "{12345678-9ABC-DEF0-1234-56789ABCDEF0}".into(), index: 7, manual: Some(manual::build("192.168.1.10/24", "192.168.1.1", "223.5.5.5, 223.6.6.6").unwrap()) };
        assert_eq!(
            netsh_plan(&act, "Wi-Fi 2"),
            vec![
                (args(&["interface", "ipv4", "set", "address", "name=Wi-Fi 2", "source=static", "address=192.168.1.10", "mask=255.255.255.0", "gateway=192.168.1.1", "gwmetric=1"]), true),
                (args(&["interface", "ipv4", "set", "dnsservers", "name=Wi-Fi 2", "source=static", "address=223.5.5.5", "register=primary", "validate=no"]), true),
                (args(&["interface", "ipv4", "add", "dnsservers", "name=Wi-Fi 2", "address=223.6.6.6", "index=2", "validate=no"]), false),
            ]
        );
        // no gateway typed and no DNS: local-only address, DNS back to automatic
        act.manual = Some(manual::build("10.0.0.5/24", "", "").unwrap());
        let plan = netsh_plan(&act, "Wi-Fi 2");
        assert_eq!(plan[0].0.last().map(String::as_str), Some("mask=255.255.255.0"));
        assert_eq!(plan[1].0.last().map(String::as_str), Some("source=dhcp"));
    }

    #[test]
    fn renew_flush_and_category_are_not_netsh() {
        for op in [Op::Renew, Op::Flush, Op::Private(true), Op::Private(false)] {
            assert!(plan(op).is_empty(), "{op:?} must stay a documented API call, not netsh");
        }
    }
}
