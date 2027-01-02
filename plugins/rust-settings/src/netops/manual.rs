//! A manual (static) IPv4 setup typed by the user: address with prefix, gateway, DNS servers.
//! Pure parsing and validation, so a typo is refused in the prompt instead of by Windows after UAC,
//! and the elevated helper only ever receives values that already passed these checks.

use std::net::Ipv4Addr;

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Manual {
    pub(crate) ip: Ipv4Addr,
    pub(crate) prefix: u8, // 1..=30
    pub(crate) gateway: Option<Ipv4Addr>,
    pub(crate) dns: Vec<Ipv4Addr>, // up to two; empty keeps DNS automatic (DHCP)
}

/// What the prompt collects, one field per Enter, prefilled with what the adapter has now.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct ManualDraft {
    pub(crate) step: u8, // 0 address/prefix, 1 gateway, 2 preferred DNS, 3 alternate DNS
    pub(crate) ip: String,
    pub(crate) gateway: String,
    pub(crate) dns: String,  // preferred DNS; empty: automatic
    pub(crate) dns2: String, // alternate DNS; empty: none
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

/// "223.5.5.5, 223.6.6.6" (comma or space separated, at most two; empty = automatic).
pub(crate) fn parse_dns(text: &str) -> Result<Vec<Ipv4Addr>, Bad> {
    let mut out = vec![];
    for part in text.split([',', ' ', ';']).filter(|p| !p.trim().is_empty()) {
        let ip: Ipv4Addr = part.trim().parse().map_err(|_| Bad::Dns)?;
        if !usable(ip) || out.contains(&ip) {
            return Err(Bad::Dns);
        }
        out.push(ip);
    }
    if out.len() > 2 {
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
        assert_eq!(build("192.168.1.10/24", "", "8.8.8.8 8.8.4.4 1.1.1.1"), Err(Bad::Dns), "at most two");
        assert_eq!(build("192.168.1.10/24", "", "8.8.8.8, 8.8.8.8"), Err(Bad::Dns), "no duplicates");
        assert_eq!(build("192.168.1.10/24", "", "dns.example"), Err(Bad::Dns));
    }
}
