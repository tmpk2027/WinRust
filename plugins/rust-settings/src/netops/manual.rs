//! A manual (static) IPv4 setup typed by the user: address with prefix, gateway, DNS servers.
//! Pure parsing and validation, so a typo is refused in the prompt instead of by Windows after UAC,
//! and the elevated helper only ever receives values that already passed these checks.

use std::net::Ipv4Addr;

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Manual {
    pub(crate) ip: Ipv4Addr,
    pub(crate) prefix: u8, // 1..=30
    pub(crate) gateway: Option<Ipv4Addr>,
    pub(crate) dns: Vec<Ipv4Addr>, // up to four; empty keeps DNS automatic (DHCP)
}

/// What the prompt collects, one field per Enter, prefilled with what the adapter has now.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct ManualDraft {
    pub(crate) step: u8, // 0 address/prefix, 1 gateway, 2 preferred DNS, 3 alternate DNS
    pub(crate) ip: String,
    pub(crate) gateway: String,
    pub(crate) dns: String,  // preferred DNS; empty: automatic
    pub(crate) dns2: String, // alternate DNS; empty: none
    pub(crate) dns_extra: Vec<String>, // 3rd/4th DNS the card already had: kept, never silently dropped
}

impl Manual {
    pub(crate) fn mask(&self) -> Ipv4Addr {
        Ipv4Addr::from(u32::MAX << (32 - self.prefix as u32))
    }
}

/// Which field is wrong, so the prompt can say so in the user's language.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Bad {
    Ip,      // not "a.b.c.d/prefix", or an address no adapter may take
    Gateway, // not an IPv4 address, or not usable as this subnet's gateway
    Dns,     // not one or two IPv4 addresses
}

fn usable(ip: Ipv4Addr) -> bool {
    !ip.is_unspecified() && !ip.is_loopback() && !ip.is_multicast() && !ip.is_link_local() && ip.octets()[0] != 0
}

/// "192.168.1.10/24" (a bare address means /24, the home-network usual).
pub(crate) fn parse_ip(text: &str) -> Result<(Ipv4Addr, u8), Bad> {
    let (addr, prefix) = match text.trim().split_once('/') {
        Some((a, p)) => (a.trim(), p.trim().parse::<u8>().map_err(|_| Bad::Ip)?),
        None => (text.trim(), 24),
    };
    let ip: Ipv4Addr = addr.parse().map_err(|_| Bad::Ip)?;
    if !usable(ip) || !(1..=30).contains(&prefix) {
        return Err(Bad::Ip);
    }
    let host = u32::from(ip) & !(u32::MAX << (32 - prefix as u32));
    if host == 0 || host == !(u32::MAX << (32 - prefix as u32)) {
        return Err(Bad::Ip); // the network or broadcast address of its own subnet
    }
    Ok((ip, prefix))
}

pub(crate) fn parse_gateway(text: &str, ip: Ipv4Addr, prefix: u8) -> Result<Option<Ipv4Addr>, Bad> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None); // no gateway: a local-only setup, allowed and said in the prompt
    }
    let gw: Ipv4Addr = text.parse().map_err(|_| Bad::Gateway)?;
    let mask = u32::MAX << (32 - prefix as u32);
    if !usable(gw) || gw == ip || u32::from(gw) & mask != u32::from(ip) & mask {
        return Err(Bad::Gateway); // a gateway outside the subnet can never be reached
    }
    let host = u32::from(gw) & !mask;
    if host == 0 || host == !mask {
        return Err(Bad::Gateway);
    }
    Ok(Some(gw))
}

/// "223.5.5.5, 223.6.6.6" (comma or space separated, at most four; empty = automatic).
pub(crate) fn parse_dns(text: &str) -> Result<Vec<Ipv4Addr>, Bad> {
    let mut out = vec![];
    for part in text.split([',', ' ', ';']).filter(|p| !p.trim().is_empty()) {
        let ip: Ipv4Addr = part.trim().parse().map_err(|_| Bad::Dns)?;
        if !usable(ip) || out.contains(&ip) {
            return Err(Bad::Dns);
        }
        out.push(ip);
    }
    if out.len() > 4 {
        return Err(Bad::Dns);
    }
    Ok(out)
}

/// One DNS field of the prompt (preferred or alternate): empty is allowed (automatic / none), a
/// typed value must be one usable IPv4 address. Which field was wrong is the prompt's to say.
pub(crate) fn parse_dns_one(text: &str) -> Result<Option<Ipv4Addr>, Bad> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let ip: Ipv4Addr = text.parse().map_err(|_| Bad::Dns)?;
    usable(ip).then_some(Some(ip)).ok_or(Bad::Dns)
}

pub(crate) fn build(ip: &str, gateway: &str, dns: &str) -> Result<Manual, Bad> {
    let (ip, prefix) = parse_ip(ip)?;
    Ok(Manual { ip, prefix, gateway: parse_gateway(gateway, ip, prefix)?, dns: parse_dns(dns)? })
}

/// The manual-IP prompt, prefilled with what the adapter has now (its address, gateway and DNS),
/// so keeping the current numbers and changing one field is the easy path.
pub(crate) fn draft(cur: Option<&crate::net::Adapter>) -> ManualDraft {
    let ip = cur.as_ref().and_then(|a| a.ipv4.iter().find(|(ip, _)| ip.octets()[..2] != [169, 254]).map(|(ip, p)| format!("{ip}/{p}"))).unwrap_or_default();
    let gateway = cur.as_ref().and_then(|a| a.gateway.iter().find(|g| g.parse::<std::net::Ipv4Addr>().is_ok()).cloned()).unwrap_or_default();
    let dns4: Vec<&String> = cur.as_ref().map(|a| a.dns.iter().filter(|d| d.parse::<std::net::Ipv4Addr>().is_ok()).collect()).unwrap_or_default();
    let dns = dns4.first().map(|d| (*d).clone()).unwrap_or_default();
    let dns2 = dns4.get(1).map(|d| (*d).clone()).unwrap_or_default();
    // a 3rd/4th DNS the card already has rides along and is kept on save:
    // prefill used to drop it silently, so saving removed it unannounced
    let dns_extra = dns4.iter().skip(2).take(2).map(|d| (*d).clone()).collect();
    ManualDraft { step: 0, ip, gateway, dns, dns2, dns_extra }
}

/// Validates one prompt field and builds the setup on the last one: Ok(Some) is ready to run.
pub(crate) fn manual_step(draft: &ManualDraft, text: &str) -> Result<Option<Manual>, Bad> {
    match draft.step {
        0 => parse_ip(text).map(|_| None),
        1 => {
            let (ip, prefix) = parse_ip(&draft.ip)?;
            parse_gateway(text, ip, prefix).map(|_| None)
        }
        2 => parse_dns_one(text).map(|_| None),
        _ => {
            // an alternate without a preferred would silently become the preferred: refuse it here
            if draft.dns.trim().is_empty() && !text.trim().is_empty() {
                return Err(Bad::Dns);
            }
            let mut typed: Vec<&str> = [draft.dns.trim(), text.trim()].into_iter().filter(|d| !d.is_empty()).collect();
            if !typed.is_empty() {
                // keep the card's existing 3rd/4th DNS (unless retyped above);
                // clearing both fields still means automatic, extras included
                for extra in &draft.dns_extra {
                    if !typed.contains(&extra.trim()) {
                        typed.push(extra.trim());
                    }
                }
            }
            build(&draft.ip, &draft.gateway, &typed.join(", ")).map(Some)
        }
    }
}

/// What the manual-IP prompt says when a field is refused.
pub(crate) fn manual_bad_text(bad: Bad) -> &'static str {
    match bad {
        Bad::Ip => t!("Не IP/префикс: пишите как 192.168.1.10/24", "Not an IP/prefix: write it like 192.168.1.10/24", zh: "IP 格式不对：照 192.168.1.10/24 这样填", tw: "IP 格式不對：照 192.168.1.10/24 這樣填", uk: "Не IP/префікс: пишіть як 192.168.1.10/24"),
        Bad::Gateway => t!("Шлюз должен быть в той же подсети, что и IP, или пустым", "Gateway must be in the same subnet as the IP, or empty", zh: "网关不对：要和 IP 同一网段，或留空", tw: "閘道不對：要和 IP 同一網段，或留空", uk: "Шлюз має бути в тій самій підмережі, що й IP, або порожній"),
        Bad::Dns => t!("DNS: один адрес, или пусто (автоматически / нет)", "DNS: one address, or empty (automatic / none)", zh: "DNS 不对：填一个地址，或留空（自动/不设）", tw: "DNS 不對：填一個位址，或留空（自動/不設）", uk: "DNS: одна адреса, або порожньо (автоматично / немає)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_home_setup_parses_and_masks() {
        let m = build("192.168.1.10/24", "192.168.1.1", "223.5.5.5, 223.6.6.6").unwrap();
        assert_eq!(m.ip.to_string(), "192.168.1.10");
        assert_eq!(m.mask().to_string(), "255.255.255.0");
        assert_eq!(m.gateway.unwrap().to_string(), "192.168.1.1");
        assert_eq!(m.dns.len(), 2);
        // a bare address is /24; no gateway and no DNS are allowed (local-only, DNS stays automatic)
        let m = build("10.0.0.5", "", "").unwrap();
        assert_eq!((m.prefix, m.gateway, m.dns.len()), (24, None, 0));
    }

    #[test]
    fn one_dns_field_is_empty_or_one_usable_address() {
        assert_eq!(parse_dns_one(""), Ok(None));
        assert_eq!(parse_dns_one(" 223.5.5.5 "), Ok(Some("223.5.5.5".parse().unwrap())));
        assert_eq!(parse_dns_one("223.5.5.5, 223.6.6.6"), Err(Bad::Dns), "one field, one address");
        assert_eq!(parse_dns_one("127.0.0.1"), Err(Bad::Dns));
        assert_eq!(parse_dns_one("dns.example"), Err(Bad::Dns));
    }

    #[test]
    fn typos_are_refused_by_field() {
        assert_eq!(build("192.168.1", "", ""), Err(Bad::Ip));
        assert_eq!(build("192.168.1.10/33", "", ""), Err(Bad::Ip));
        assert_eq!(build("192.168.1.0/24", "", ""), Err(Bad::Ip), "network address");
        assert_eq!(build("192.168.1.255/24", "", ""), Err(Bad::Ip), "broadcast address");
        assert_eq!(build("127.0.0.1/24", "", ""), Err(Bad::Ip));
        assert_eq!(build("169.254.1.2/16", "", ""), Err(Bad::Ip));
        assert_eq!(build("192.168.1.10/24", "192.168.2.1", ""), Err(Bad::Gateway), "gateway outside the subnet");
        assert_eq!(build("192.168.1.10/24", "192.168.1.10", ""), Err(Bad::Gateway), "gateway is the address itself");
        assert_eq!(build("192.168.1.10/24", "router", ""), Err(Bad::Gateway));
        assert_eq!(build("192.168.1.10/24", "", "8.8.8.8 8.8.4.4 1.1.1.1 9.9.9.9 1.0.0.1"), Err(Bad::Dns), "at most four");
        assert_eq!(build("192.168.1.10/24", "", "8.8.8.8 8.8.4.4 1.1.1.1").unwrap().dns.len(), 3, "a third DNS is kept");
        assert_eq!(build("192.168.1.10/24", "", "8.8.8.8, 8.8.8.8"), Err(Bad::Dns), "no duplicates");
        assert_eq!(build("192.168.1.10/24", "", "dns.example"), Err(Bad::Dns));
    }
}
