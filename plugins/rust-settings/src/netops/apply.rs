//! The doing half of the adapter actions (`super`): the elevated `--net` helper, netsh with fixed argument
//! arrays (a system tool by its full System32 path, no shell), the Network List Manager category, and the
//! two calls a signed-in user may make alone (DHCP renew, DNS flush). Each reads the adapter back first.

use super::verify::{Part, applied_parts, exit_code, from_exit_code, verify_parts};
use super::{Action, DNS, Op, encode_cli, parse_cli};
use crate::net;
use std::time::Duration;
use windows_sys::Win32::NetworkManagement::IpHelper::*;

/// Entry point for the elevated helper: `rust-settings.exe --net ...`. Exit code: 0 done and verified,
/// 2 invalid arguments, `verify::exit_code` (parts that did not take / already in effect), 1 else.
pub(crate) fn run_cli(args: &[String]) -> i32 {
    let Some(act) = parse_cli(args) else { return 2 };
    apply(&act).map_or_else(|(bad, applied)| exit_code(&bad, &applied), |()| 0)
}

/// Does the action and verifies it by reading the adapter back, part by part; the card must still be
/// the one the row was built for (same GUID, same name). Err is (parts not as asked, parts already in
/// effect): a half-applied setup names both halves, the working half not rolled back (and said so).
pub(crate) fn apply(act: &Action) -> Result<(), (Vec<Part>, Vec<Part>)> {
    let Some(cur) = net::adapters().into_iter().find(|a| a.guid.eq_ignore_ascii_case(&act.guid)) else { return Err((vec![Part::Adapter], vec![])) };
    if cur.name != act.name { return Err((vec![Part::Adapter], vec![])); }
    let plan = netsh_plan(act, &act.name);
    if !plan.is_empty() {
        // a refused must-succeed step stops the rest (no DNS piled onto an address that did not take),
        // but the card is still read back: earlier steps may already be in effect, and are named
        let mut refused = None;
        for (args, must, part) in &plan {
            let argv: Vec<&str> = args.iter().map(String::as_str).collect();
            if !netsh(&argv) && *must { refused = Some(*part); break; }
        }
        // read back until every part reports as asked (enabling a card or taking a lease is not
        // instant); what is still different after the wait is the failure, named part by part
        let mut bad = verify_parts(act, card(act).as_ref(), &dns_configured(act, false), &dns_configured(act, true));
        for _ in 0..10 {
            if bad.is_empty() { break; }
            std::thread::sleep(Duration::from_millis(400));
            bad = verify_parts(act, card(act).as_ref(), &dns_configured(act, false), &dns_configured(act, true));
        }
        // Windows refused the step itself, even where the read-back looks right
        if let Some(part) = refused.filter(|p| !bad.contains(p)) { bad.push(part); }
        return if bad.is_empty() { Ok(()) } else { Err((bad.clone(), applied_parts(act, &bad))) };
    }
    let done = match act.op {
        Op::Flush => flush_dns(),
        Op::Renew => renew(cur.index) == 0,
        Op::Private(on) => set_category(act, on),
        _ => false, // every other op has a netsh plan above
    };
    if done { Ok(()) } else { Err((vec![Part::Action], vec![])) }
}

/// The netsh commands of an action as (argument array, must succeed, the part it writes) steps, in
/// order: pure, so the exact commands are unit-tested. Empty for the actions that are not netsh
/// (renew, flush, category). Only the IPv6-DNS reset is best-effort as a step (a card with IPv6 off
/// refuses it); reading it back still decides, so a stale IPv6 DNS is reported, not claimed away.
fn netsh_plan(act: &Action, adapter: &str) -> Vec<(Vec<String>, bool, Part)> {
    let op = act.op;
    let name = format!("name={adapter}");
    let step = |args: &[&str], must: bool, part: Part| (args.iter().map(|a| a.to_string()).collect::<Vec<_>>(), must, part);
    match op {
        Op::Enable(on) => vec![step(&["interface", "set", "interface", &name, if on { "admin=enabled" } else { "admin=disabled" }], true, Part::State)],
        // automatic means the address and the DNS, like Windows' own switch: IPv4 and IPv6 DNS too
        Op::IpAuto => vec![
            step(&["interface", "ipv4", "set", "address", &name, "source=dhcp"], true, Part::Dhcp),
            step(&["interface", "ipv4", "set", "dnsservers", &name, "source=dhcp"], true, Part::Dns),
            step(&["interface", "ipv6", "set", "dnsservers", &name, "source=dhcp"], false, Part::Dns6),
        ],
        Op::DnsAuto => vec![
            step(&["interface", "ipv4", "set", "dnsservers", &name, "source=dhcp"], true, Part::Dns),
            step(&["interface", "ipv6", "set", "dnsservers", &name, "source=dhcp"], false, Part::Dns6),
        ],
        Op::Dns(i) => {
            let (primary, secondary) = DNS[i];
            vec![
                step(&["interface", "ipv4", "set", "dnsservers", &name, "source=static", &format!("address={primary}"), "register=primary", "validate=no"], true, Part::Dns),
                step(&["interface", "ipv4", "add", "dnsservers", &name, &format!("address={secondary}"), "index=2", "validate=no"], true, Part::Dns2),
            ]
        }
        Op::Manual => {
            let Some(m) = &act.manual else { return vec![] };
            let mut steps = vec![];
            let mut addr = vec!["interface".into(), "ipv4".into(), "set".into(), "address".into(), name.clone(), "source=static".into(), format!("address={}", m.ip), format!("mask={}", m.mask())];
            match m.gateway {
                Some(gw) => {
                    addr.push(format!("gateway={gw}"));
                    addr.push("gwmetric=1".into());
                }
                // an empty gateway field means no gateway: say so, or netsh keeps the old one.
                // Reading back decides (verify::Part::Gateway): a gateway that remains is a failure
                None => addr.push("gateway=none".into()),
            }
            steps.push((addr, true, Part::Ip));
            if m.dns.is_empty() {
                // no DNS typed: back to automatic, so a stale manual DNS does not outlive the setup
                steps.push((vec!["interface".into(), "ipv4".into(), "set".into(), "dnsservers".into(), name.clone(), "source=dhcp".into()], true, Part::Dns));
            } else {
                steps.push((vec!["interface".into(), "ipv4".into(), "set".into(), "dnsservers".into(), name.clone(), "source=static".into(), format!("address={}", m.dns[0]), "register=primary".into(), "validate=no".into()], true, Part::Dns));
                if let Some(second) = m.dns.get(1) {
                    steps.push((vec!["interface".into(), "ipv4".into(), "add".into(), "dnsservers".into(), name, format!("address={second}"), "index=2".into(), "validate=no".into()], true, Part::Dns2));
                }
            }
            steps
        }
        Op::Renew | Op::Flush | Op::Private(_) => vec![],
    }
}

fn card(act: &Action) -> Option<net::Adapter> {
    net::adapters().into_iter().find(|a| a.guid.eq_ignore_ascii_case(&act.guid))
}

/// The DNS servers set by hand on the card (the registry `NameServer`), empty when they come from
/// DHCP: what netsh writes, so it verifies a DNS change even while the card is unplugged.
fn dns_configured(act: &Action, ipv6: bool) -> String {
    let stack = if ipv6 { "Tcpip6" } else { "Tcpip" };
    let key = format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{stack}\Parameters\Interfaces\{}", act.guid);
    winrust_common::reg::get_text(&key, "NameServer").unwrap_or_default()
}

/// netsh.exe by its full System32 path with a fixed argument array, hidden, waited for: its exit code.
fn netsh(args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    winrust_common::run::output(
        std::process::Command::new(winrust_common::launch::system_program("netsh.exe")).args(args).creation_flags(0x0800_0000), // CREATE_NO_WINDOW
        std::time::Duration::from_secs(60),
    )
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

/// How an action ended, with its reason kept: never a bare "cancelled" for a helper that never
/// started or a wait that timed out. The wait is bounded (the UAC prompt itself is the user's).
pub(crate) enum Elev {
    Done,              // done and read back as asked
    Cancelled,         // the user declined the UAC prompt
    LaunchFailed(u32), // the elevated helper never started (the Windows error)
    TimedOut,          // the helper outlived the wait; it may still be running
    Failed(Vec<Part>, Vec<Part>), // ran: these parts did not take, these are already in effect (not rolled back)
}
const ELEVATED_WAIT_MS: u32 = 120_000;

/// Runs `rust-settings.exe --net ...` elevated through one UAC prompt and waits for it, bounded.
pub(crate) fn elevated(act: &Action) -> Elev {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError, WAIT_OBJECT_0},
        System::Threading::{GetExitCodeProcess, WaitForSingleObject},
        UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
    };
    let Ok(me) = std::env::current_exe() else { return Elev::LaunchFailed(2) }; // ERROR_FILE_NOT_FOUND-ish: no exe to elevate, not a cancellation
    let args = encode_cli(act).iter().map(|a| quote_win_arg(a)).collect::<Vec<_>>().join(" ");
    let (verb, exe, params) = (crate::sys::wide("runas"), crate::sys::wide(&me.to_string_lossy()), crate::sys::wide(&args));
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    (info.lpVerb, info.lpFile, info.lpParameters) = (verb.as_ptr(), exe.as_ptr(), params.as_ptr());
    unsafe {
        if ShellExecuteExW(&mut info) == 0 {
            let error = GetLastError();
            return if error == ERROR_CANCELLED { Elev::Cancelled } else { Elev::LaunchFailed(error) };
        }
        if info.hProcess.is_null() {
            return Elev::LaunchFailed(0);
        }
        if WaitForSingleObject(info.hProcess, ELEVATED_WAIT_MS) != WAIT_OBJECT_0 {
            CloseHandle(info.hProcess); // the helper keeps running; killing it mid-netsh could leave half a setup
            return Elev::TimedOut;
        }
        let mut code = 1u32;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        match code {
            0 => Elev::Done,
            code => match from_exit_code(code) {
                Some((bad, applied)) => Elev::Failed(bad, applied),
                None => Elev::Failed(vec![Part::Action], vec![]),
            },
        }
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
    use super::super::verify::Part;
    use super::{netsh_plan, quote_win_arg};

    #[test]
    fn quote_win_arg_handles_spaces_quotes_and_trailing_backslashes() {
        assert_eq!(quote_win_arg("enable"), "enable");
        assert_eq!(quote_win_arg("Wi-Fi 2"), "\"Wi-Fi 2\"");
        assert_eq!(quote_win_arg(r"C:\Program Files\"), r#""C:\Program Files\\""#);
        assert_eq!(quote_win_arg(r#"a\"b"#), r#""a\\\"b""#);
    }

    fn plan(op: Op) -> Vec<(Vec<String>, bool, Part)> {
        let act = Action { op, name: "Wi-Fi 2".into(), guid: "{12345678-9ABC-DEF0-1234-56789ABCDEF0}".into(), index: 7, manual: None };
        netsh_plan(&act, "Wi-Fi 2")
    }

    fn args(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn enable_and_disable_are_one_must_succeed_netsh_step() {
        assert_eq!(plan(Op::Enable(true)), vec![(args(&["interface", "set", "interface", "name=Wi-Fi 2", "admin=enabled"]), true, Part::State)]);
        assert_eq!(plan(Op::Enable(false)), vec![(args(&["interface", "set", "interface", "name=Wi-Fi 2", "admin=disabled"]), true, Part::State)]);
    }

    #[test]
    fn ip_auto_is_dhcp_and_dns_auto_resets_v4_then_v6_best_effort() {
        // automatic returns the DNS too, like Windows' own switch; only the IPv6 step is best-effort
        assert_eq!(
            plan(Op::IpAuto),
            vec![
                (args(&["interface", "ipv4", "set", "address", "name=Wi-Fi 2", "source=dhcp"]), true, Part::Dhcp),
                (args(&["interface", "ipv4", "set", "dnsservers", "name=Wi-Fi 2", "source=dhcp"]), true, Part::Dns),
                (args(&["interface", "ipv6", "set", "dnsservers", "name=Wi-Fi 2", "source=dhcp"]), false, Part::Dns6),
            ]
        );
        assert_eq!(
            plan(Op::DnsAuto),
            vec![
                (args(&["interface", "ipv4", "set", "dnsservers", "name=Wi-Fi 2", "source=dhcp"]), true, Part::Dns),
                (args(&["interface", "ipv6", "set", "dnsservers", "name=Wi-Fi 2", "source=dhcp"]), false, Part::Dns6),
            ]
        );
    }

    #[test]
    fn each_public_dns_sets_its_primary_then_adds_its_secondary() {
        for (op, primary, secondary) in [(Op::Dns(0), "223.5.5.5", "223.6.6.6"), (Op::Dns(1), "114.114.114.114", "114.114.115.115"), (Op::Dns(2), "8.8.8.8", "8.8.4.4")] {
            assert_eq!(
                plan(op),
                vec![
                    (args(&["interface", "ipv4", "set", "dnsservers", "name=Wi-Fi 2", "source=static", &format!("address={primary}"), "register=primary", "validate=no"]), true, Part::Dns),
                    (args(&["interface", "ipv4", "add", "dnsservers", "name=Wi-Fi 2", &format!("address={secondary}"), "index=2", "validate=no"]), true, Part::Dns2),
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
                (args(&["interface", "ipv4", "set", "address", "name=Wi-Fi 2", "source=static", "address=192.168.1.10", "mask=255.255.255.0", "gateway=192.168.1.1", "gwmetric=1"]), true, Part::Ip),
                (args(&["interface", "ipv4", "set", "dnsservers", "name=Wi-Fi 2", "source=static", "address=223.5.5.5", "register=primary", "validate=no"]), true, Part::Dns),
                (args(&["interface", "ipv4", "add", "dnsservers", "name=Wi-Fi 2", "address=223.6.6.6", "index=2", "validate=no"]), true, Part::Dns2),
            ]
        );
        // no gateway typed and no DNS: local-only address, DNS back to automatic. The empty
        // gateway is said out loud (gateway=none): omitting it would keep the old gateway
        act.manual = Some(manual::build("10.0.0.5/24", "", "").unwrap());
        let plan = netsh_plan(&act, "Wi-Fi 2");
        assert_eq!(plan[0].0, args(&["interface", "ipv4", "set", "address", "name=Wi-Fi 2", "source=static", "address=10.0.0.5", "mask=255.255.255.0", "gateway=none"]));
        assert_eq!(plan[1].0.last().map(String::as_str), Some("source=dhcp"));
        // an empty gateway with a DNS typed clears the gateway the same way
        act.manual = Some(manual::build("10.0.0.5/24", "", "223.5.5.5").unwrap());
        assert_eq!(netsh_plan(&act, "Wi-Fi 2")[0].0.last().map(String::as_str), Some("gateway=none"));
    }

    #[test]
    fn renew_flush_and_category_are_not_netsh() {
        for op in [Op::Renew, Op::Flush, Op::Private(true), Op::Private(false)] {
            assert!(plan(op).is_empty(), "{op:?} must stay a documented API call, not netsh");
        }
    }
}
