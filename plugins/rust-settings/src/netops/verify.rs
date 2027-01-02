//! Reading an adapter action back, part by part: which parts of what was asked for Windows does not
//! report yet (or at all). Pure over the adapter as read and its configured DNS, so the rule — a
//! secondary DNS or an IPv6 DNS that did not take is a failure, not a success — is unit-tested, and
//! the bottom bar can name the part that failed instead of a bare "Windows refused".

use super::{Action, DNS, Op};
use crate::net;

/// One part of an action that can fail on its own, named in the failure message.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Part {
    Adapter, // the card is gone (or renamed) since the row was built
    State,   // enabled/disabled did not change
    Dhcp,    // the address is not automatic again
    Ip,      // the manual address is not on the card
    Prefix,  // the address is there with another prefix length
    Gateway, // the gateway is missing, or one remains where none was asked
    Dns,     // the preferred (or automatic) IPv4 DNS
    Dns2,    // the alternate IPv4 DNS
    Dns6,    // the IPv6 DNS that was written (automatic again)
    Action,  // a step Windows refused outright
}

const PARTS: [Part; 10] = [Part::Adapter, Part::State, Part::Dhcp, Part::Ip, Part::Prefix, Part::Gateway, Part::Dns, Part::Dns2, Part::Dns6, Part::Action];

/// The parts as a bit mask: the elevated helper's exit code carries it back to the window
/// (`0x400 | mask`), so a failure through UAC names its parts like an in-process one does.
pub(crate) fn mask_of(parts: &[Part]) -> u32 {
    parts.iter().fold(0, |m, p| m | 1 << PARTS.iter().position(|q| q == p).unwrap_or(9))
}

pub(crate) fn parts_of(mask: u32) -> Vec<Part> {
    PARTS.iter().copied().filter(|p| mask & (1 << PARTS.iter().position(|q| q == p).unwrap_or(9)) != 0).collect()
}

/// The helper's exit code for a failure: `0x400`, the parts that did not take in the low mask, and
/// the parts that read back as asked (already in effect, not rolled back) in the high mask, so a
/// half-applied setup through UAC is reported part by part like an in-process one.
pub(crate) fn exit_code(bad: &[Part], applied: &[Part]) -> i32 {
    (0x400 | mask_of(bad) | mask_of(applied) << 16) as i32
}

/// The (did not take, already in effect) parts an exit code from `exit_code` carries, None for a
/// code that is not one of those.
pub(crate) fn from_exit_code(code: u32) -> Option<(Vec<Part>, Vec<Part>)> {
    (code & 0x400 != 0).then(|| (parts_of(code & 0x3FF), parts_of(code >> 16)))
}

/// Every part `act` asks Windows for, in the order the failure message names them: the parts a
/// half-applied setup is split into. Renew/flush/category have no read-back parts.
pub(crate) fn expected_parts(act: &Action) -> Vec<Part> {
    match act.op {
        Op::Enable(_) => vec![Part::State],
        Op::IpAuto => vec![Part::Dhcp, Part::Dns, Part::Dns6],
        Op::DnsAuto => vec![Part::Dns, Part::Dns6],
        Op::Dns(_) => vec![Part::Dns, Part::Dns2],
        Op::Manual => {
            let mut parts = vec![Part::Ip, Part::Prefix, Part::Gateway];
            match act.manual.as_ref().map_or(0, |m| m.dns.len()) {
                0 | 1 => parts.push(Part::Dns),
                _ => parts.extend([Part::Dns, Part::Dns2]),
            }
            parts
        }
        Op::Renew | Op::Flush | Op::Private(_) => vec![],
    }
}

/// The parts of `act` that read back as asked when `bad` did not: already in effect, and said so
/// (they are not rolled back — undoing a working address/DNS half could cut the connection the
/// user is fixing it over; the message names them instead).
pub(crate) fn applied_parts(act: &Action, bad: &[Part]) -> Vec<Part> {
    if bad.contains(&Part::Adapter) {
        return vec![]; // the card itself is gone: nothing about it can be claimed as in effect
    }
    // a prefix is only in effect on the address that was asked for: with the IP itself missing,
    // verify names Ip alone, and the prefix must not be claimed as the half that worked
    expected_parts(act).into_iter().filter(|p| !bad.contains(p) && !(*p == Part::Prefix && bad.contains(&Part::Ip))).collect()
}

/// The DNS servers set by hand, as the registry `NameServer` lists them (comma or space separated).
fn configured(list: &str) -> Vec<&str> {
    list.split([',', ' ']).map(str::trim).filter(|d| !d.is_empty()).collect()
}

/// What of `act` the adapter does not report: empty means done and verified. `card` is the adapter
/// read back by GUID; `dns4`/`dns6` are its configured (by-hand) DNS servers, empty when automatic.
pub(crate) fn verify_parts(act: &Action, card: Option<&net::Adapter>, dns4: &str, dns6: &str) -> Vec<Part> {
    let Some(a) = card else { return vec![Part::Adapter] };
    let (dns4, dns6) = (configured(dns4), configured(dns6));
    let mut bad = vec![];
    match act.op {
        Op::Enable(on) => {
            if a.disabled == on {
                bad.push(Part::State);
            }
        }
        Op::IpAuto => {
            if !a.dhcp {
                bad.push(Part::Dhcp);
            }
            if !dns4.is_empty() {
                bad.push(Part::Dns);
            }
            if !dns6.is_empty() {
                bad.push(Part::Dns6);
            }
        }
        Op::DnsAuto => {
            if !dns4.is_empty() {
                bad.push(Part::Dns);
            }
            if !dns6.is_empty() {
                bad.push(Part::Dns6);
            }
        }
        Op::Dns(i) => {
            let (primary, secondary) = DNS[i];
            if dns4.first() != Some(&primary) {
                bad.push(Part::Dns);
            }
            if dns4.get(1) != Some(&secondary) || dns4.len() != 2 {
                bad.push(Part::Dns2);
            }
        }
        Op::Manual => {
            let Some(m) = &act.manual else { return vec![Part::Action] };
            if a.dhcp || !a.ipv4.iter().any(|(ip, _)| *ip == m.ip) {
                bad.push(Part::Ip);
            } else if !a.ipv4.iter().any(|(ip, p)| *ip == m.ip && *p == m.prefix) {
                bad.push(Part::Prefix);
            }
            let gateways: Vec<&str> = a.gateway.iter().map(String::as_str).filter(|g| g.parse::<std::net::Ipv4Addr>().is_ok()).collect();
            match m.gateway {
                Some(gw) if !gateways.iter().any(|g| *g == gw.to_string()) => bad.push(Part::Gateway),
                None if !gateways.is_empty() => bad.push(Part::Gateway),
                _ => {}
            }
            match m.dns.len() {
                0 => {
                    if !dns4.is_empty() {
                        bad.push(Part::Dns);
                    }
                }
                1 => {
                    if dns4 != [m.dns[0].to_string().as_str()] {
                        bad.push(Part::Dns);
                    }
                }
                _ => {
                    // the whole list as typed (2-4 servers), in order: a third
                    // DNS dropped or an extra one left is a failure, not success
                    let want: Vec<String> = m.dns.iter().map(|d| d.to_string()).collect();
                    if dns4.first().is_none_or(|d| *d != want[0]) {
                        bad.push(Part::Dns);
                    }
                    if dns4.len() != want.len() || dns4.iter().skip(1).zip(&want[1..]).any(|(got, want)| *got != want.as_str()) {
                        bad.push(Part::Dns2);
                    }
                }
            }
        }
        Op::Renew | Op::Flush | Op::Private(_) => {} // verified by their own calls, not by reading back
    }
    bad
}

/// A part's name for the failure message.
fn part_text(part: Part) -> &'static str {
    match part {
        Part::Adapter => t!("адаптер не найден", "the adapter was not found", zh: "找不到网卡", tw: "找不到網路介面卡", uk: "адаптер не знайдено"),
        Part::State => t!("включение/отключение", "enable/disable", zh: "启用/禁用", tw: "啟用/停用", uk: "увімкнення/вимкнення"),
        Part::Dhcp => t!("автоматический IP (DHCP)", "automatic IP (DHCP)", zh: "自动 IP (DHCP)", tw: "自動 IP (DHCP)", uk: "автоматичний IP (DHCP)"),
        Part::Ip => t!("IP-адрес", "the IP address", zh: "IP 地址", tw: "IP 位址", uk: "IP-адреса"),
        Part::Prefix => t!("префикс подсети", "the subnet prefix", zh: "子网前缀", tw: "子網路前綴", uk: "префікс підмережі"),
        Part::Gateway => t!("шлюз", "the gateway", zh: "网关", tw: "閘道", uk: "шлюз"),
        Part::Dns => t!("основной DNS", "the preferred DNS", zh: "首选 DNS", tw: "慣用 DNS", uk: "основний DNS"),
        Part::Dns2 => t!("дополнительный DNS", "the alternate DNS", zh: "备用 DNS", tw: "備用 DNS", uk: "додатковий DNS"),
        Part::Dns6 => t!("DNS IPv6", "the IPv6 DNS", zh: "IPv6 DNS", tw: "IPv6 DNS", uk: "DNS IPv6"),
        Part::Action => t!("действие отклонено Windows", "Windows refused the action", zh: "Windows 拒绝了这个操作", tw: "Windows 拒絕了這個操作", uk: "дію відхилено Windows"),
    }
}

/// The bottom-bar failure: which card, which parts did not take, and — when the setup only half
/// took — which parts are already in effect and were not rolled back, said out loud instead of a
/// bare failure that leaves the user guessing what state the card is in now.
pub(crate) fn failed_text(name: &str, bad: &[Part], applied: &[Part]) -> String {
    let list = bad.iter().map(|p| part_text(*p)).collect::<Vec<_>>().join(", ");
    if applied.is_empty() {
        return tf!("Не удалось: «{name}» — не применилось: {list}", "Failed on \"{name}\": {list} did not take", ja: "失敗しました:「{name}」— 適用されませんでした: {list}", pt: "Falhou em \"{name}\": {list} não foi aplicado", zh: "“{name}”没改成：{list}没生效", es: "Falló en «{name}»: {list} no se aplicó", de: "Fehlgeschlagen bei „{name}“: {list} wurde nicht übernommen", fr: "Échec sur « {name} » : {list} n’a pas été appliqué", tr: "\"{name}\" başarısız: {list} uygulanmadı", tw: "「{name}」沒改成：{list}沒生效", uk: "Не вдалося: «{name}» — не застосувалося: {list}");
    }
    let done = applied.iter().map(|p| part_text(*p)).collect::<Vec<_>>().join(", ");
    tf!("«{name}» применилось частично: {done} — уже действует и не откачено; не применилось: {list}", "\"{name}\" only partly took: {done} is already in effect and was not rolled back; {list} did not take", ja: "「{name}」は一部だけ適用されました: {done} は既に有効で、元に戻されていません。適用されなかったもの: {list}", pt: "\"{name}\" foi aplicado só em parte: {done} já está em vigor e não foi revertido; {list} não foi aplicado", zh: "“{name}”只改成一部分：{done}已生效（没有回滚）；{list}没生效", es: "«{name}» se aplicó solo en parte: {done} ya está en vigor y no se revirtió; {list} no se aplicó", de: "„{name}“ wurde nur teilweise übernommen: {done} ist bereits wirksam und wurde nicht zurückgenommen; {list} wurde nicht übernommen", fr: "« {name} » n’a été appliqué qu’en partie : {done} est déjà en vigueur et n’a pas été annulé ; {list} n’a pas été appliqué", tr: "\"{name}\" yalnızca kısmen uygulandı: {done} zaten geçerli ve geri alınmadı; {list} uygulanmadı", tw: "「{name}」只改成一部分：{done}已生效（沒有回復原狀）；{list}沒生效", uk: "«{name}» застосувалося частково: {done} — уже діє і не відкочено; не застосувалося: {list}")
}

#[cfg(test)]
mod tests {
    use super::super::manual;
    use super::*;

    fn act(op: Op) -> Action {
        Action { op, name: "Wi-Fi 2".into(), guid: "{12345678-9ABC-DEF0-1234-56789ABCDEF0}".into(), index: 7, manual: None }
    }

    fn card(dhcp: bool) -> net::Adapter {
        net::Adapter {
            name: "Wi-Fi 2".into(), guid: "{12345678-9ABC-DEF0-1234-56789ABCDEF0}".into(), index: 7,
            disabled: false, private: Some(true), dns_static: false, desc: String::new(), wifi: true,
            up: true, speed: 0, ipv4: vec![("192.168.1.10".parse().unwrap(), 24)], ipv6: vec![],
            gateway: vec!["192.168.1.1".into()], dns: vec![], mac: String::new(), traffic: (0, 0),
            dhcp, internet: Some(true),
        }
    }

    fn manual_act() -> Action {
        let mut a = act(Op::Manual);
        a.manual = Some(manual::build("192.168.1.10/24", "192.168.1.1", "223.5.5.5, 223.6.6.6").unwrap());
        a
    }

    #[test]
    fn a_manual_setup_verifies_every_part() {
        let a = manual_act();
        assert_eq!(verify_parts(&a, Some(&card(false)), "223.5.5.5,223.6.6.6", ""), Vec::<Part>::new());
        // the alternate DNS missing is a failure, not a success
        assert_eq!(verify_parts(&a, Some(&card(false)), "223.5.5.5", ""), vec![Part::Dns2]);
        assert_eq!(verify_parts(&a, Some(&card(false)), "223.6.6.6,223.5.5.5", ""), vec![Part::Dns, Part::Dns2], "order matters");
        let mut wrong_prefix = card(false);
        wrong_prefix.ipv4 = vec![("192.168.1.10".parse().unwrap(), 16)];
        assert_eq!(verify_parts(&a, Some(&wrong_prefix), "223.5.5.5,223.6.6.6", ""), vec![Part::Prefix]);
        let mut no_gateway = card(false);
        no_gateway.gateway = vec![];
        assert_eq!(verify_parts(&a, Some(&no_gateway), "223.5.5.5,223.6.6.6", ""), vec![Part::Gateway]);
        assert_eq!(verify_parts(&a, Some(&card(true)), "223.5.5.5,223.6.6.6", ""), vec![Part::Ip], "still DHCP: not manual");
        assert_eq!(verify_parts(&a, None, "", ""), vec![Part::Adapter]);
    }

    #[test]
    fn automatic_verifies_dhcp_and_both_dns_families() {
        assert_eq!(verify_parts(&act(Op::IpAuto), Some(&card(true)), "", ""), Vec::<Part>::new());
        assert_eq!(verify_parts(&act(Op::IpAuto), Some(&card(true)), "223.5.5.5", ""), vec![Part::Dns], "DNS left manual");
        assert_eq!(verify_parts(&act(Op::IpAuto), Some(&card(true)), "", "2400:3200::1"), vec![Part::Dns6], "IPv6 DNS left manual");
        assert_eq!(verify_parts(&act(Op::IpAuto), Some(&card(false)), "223.5.5.5", "2400:3200::1"), vec![Part::Dhcp, Part::Dns, Part::Dns6]);
        assert_eq!(verify_parts(&act(Op::DnsAuto), Some(&card(false)), "", "2400:3200::1"), vec![Part::Dns6]);
    }

    #[test]
    fn a_public_dns_verifies_primary_and_secondary() {
        assert_eq!(verify_parts(&act(Op::Dns(0)), Some(&card(true)), "223.5.5.5 223.6.6.6", ""), Vec::<Part>::new());
        assert_eq!(verify_parts(&act(Op::Dns(0)), Some(&card(true)), "223.5.5.5", ""), vec![Part::Dns2]);
        assert_eq!(verify_parts(&act(Op::Dns(2)), Some(&card(true)), "223.5.5.5,223.6.6.6", ""), vec![Part::Dns, Part::Dns2]);
    }

    #[test]
    fn parts_round_trip_through_the_exit_mask_and_are_named() {
        for parts in [vec![], vec![Part::Dns2], vec![Part::Ip, Part::Gateway, Part::Dns6], PARTS.to_vec()] {
            assert_eq!(parts_of(mask_of(&parts)), parts);
        }
        let text = failed_text("Wi-Fi 2", &[Part::Dns2], &[]);
        assert!(text.contains("Wi-Fi 2") && text.len() > "Wi-Fi 2".len());
    }

    #[test]
    fn a_half_applied_setup_names_both_halves_and_the_exit_code_carries_them() {
        // the address and gateway took, the alternate DNS did not: both halves are named
        let a = manual_act();
        let bad = vec![Part::Dns2];
        let applied = applied_parts(&a, &bad);
        assert_eq!(applied, vec![Part::Ip, Part::Prefix, Part::Gateway, Part::Dns]);
        let text = failed_text("Wi-Fi 2", &bad, &applied);
        assert!(text.contains("Wi-Fi 2") && text.len() > failed_text("Wi-Fi 2", &bad, &[]).len(), "the partial text says more than the bare failure: {text}");
        // with the IP itself missing the prefix is not claimed as the half that worked
        assert_eq!(applied_parts(&a, &[Part::Ip, Part::Gateway, Part::Dns, Part::Dns2]), Vec::<Part>::new());
        // both masks round-trip through the elevated helper's exit code; other codes are not ours
        assert_eq!(from_exit_code(exit_code(&bad, &applied) as u32), Some((bad, applied)));
        assert_eq!(from_exit_code(0), None);
        assert_eq!(from_exit_code(1), None);
        assert_eq!(from_exit_code(2), None);
        // every op's expected parts are exactly what its verify can name
        assert_eq!(expected_parts(&act(Op::IpAuto)), vec![Part::Dhcp, Part::Dns, Part::Dns6]);
        assert_eq!(expected_parts(&act(Op::Dns(0))), vec![Part::Dns, Part::Dns2]);
        assert_eq!(expected_parts(&act(Op::Flush)), Vec::<Part>::new());
    }

    #[test]
    fn an_empty_gateway_verifies_only_when_no_gateway_remains() {
        let mut a = act(Op::Manual);
        a.manual = Some(manual::build("192.168.1.10/24", "", "223.5.5.5").unwrap());
        // the old gateway still on the card (gateway=none not honoured) is a failure, not a success
        assert_eq!(verify_parts(&a, Some(&card(false)), "223.5.5.5", ""), vec![Part::Gateway]);
        let mut cleared = card(false);
        cleared.gateway = vec![];
        assert_eq!(verify_parts(&a, Some(&cleared), "223.5.5.5", ""), Vec::<Part>::new());
        // an IPv6 gateway beside it is not the IPv4 one that had to go
        cleared.gateway = vec!["fe80::1".into()];
        assert_eq!(verify_parts(&a, Some(&cleared), "223.5.5.5", ""), Vec::<Part>::new());
    }
}
