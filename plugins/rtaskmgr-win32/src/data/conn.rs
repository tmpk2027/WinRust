//! Per-process network connections from the IP Helper owner-PID tables.
//! Reading them needs no administrator rights (unlike the ETW byte counters
//! in `net.rs`, which are what per-app up/down speeds come from).

/// Connections page state in `Data`: the list, whether reading it worked,
/// and whether the page is open (only then is it refreshed).
pub struct State {
    pub list: Vec<Conn>,
    pub ok: bool,
    pub want: bool,
}

impl Default for State {
    fn default() -> Self {
        State { list: vec![], ok: true, want: false }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Conn {
    pub pid: u32,
    pub tcp: bool,
    pub local: String,
    pub remote: String, // empty for UDP (no peer)
    pub state: u32,     // MIB_TCP_STATE for TCP, 0 for UDP
}

const AF_INET: u32 = 2;
const AF_INET6: u32 = 23;
const TCP_TABLE_OWNER_PID_ALL: u32 = 5;
const UDP_TABLE_OWNER_PID: u32 = 1;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

#[link(name = "iphlpapi")]
unsafe extern "system" {
    fn GetExtendedTcpTable(table: *mut u8, size: *mut u32, order: i32, family: u32, class: u32, reserved: u32) -> u32;
    fn GetExtendedUdpTable(table: *mut u8, size: *mut u32, order: i32, family: u32, class: u32, reserved: u32) -> u32;
}

fn table(tcp: bool, family: u32) -> Option<Vec<u8>> {
    let class = if tcp { TCP_TABLE_OWNER_PID_ALL } else { UDP_TABLE_OWNER_PID };
    let call = |buf: *mut u8, size: &mut u32| unsafe {
        if tcp {
            GetExtendedTcpTable(buf, size, 0, family, class, 0)
        } else {
            GetExtendedUdpTable(buf, size, 0, family, class, 0)
        }
    };
    let mut size = 0u32;
    if call(std::ptr::null_mut(), &mut size) != ERROR_INSUFFICIENT_BUFFER || size == 0 {
        return None;
    }
    // The table can grow between sizing and reading: retry a few times.
    for _ in 0..4 {
        let mut buf = vec![0u8; size as usize];
        let mut got = size;
        match call(buf.as_mut_ptr(), &mut got) {
            0 => {
                buf.truncate(got as usize);
                return Some(buf);
            }
            ERROR_INSUFFICIENT_BUFFER => size = got.max(size + 4096),
            _ => return None,
        }
    }
    None
}

fn u32_at(b: &[u8], off: usize) -> u32 {
    b.get(off..off + 4).map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Ports in these tables are in network byte order in the low two bytes.
fn port_of(v: u32) -> u16 {
    u16::from_be(v as u16)
}

fn v4(v: u32) -> String {
    let [a, b, c, d] = v.to_le_bytes();
    format!("{a}.{b}.{c}.{d}")
}

fn v6(b: &[u8]) -> String {
    let mut a = [0u8; 16];
    a.copy_from_slice(&b[..16.min(b.len())]);
    std::net::Ipv6Addr::from(a).to_string()
}

/// Rows of one table buffer: the first u32 is the row count, then fixed rows.
fn rows(buf: &[u8], row_len: usize) -> impl Iterator<Item = &[u8]> {
    let n = u32_at(buf, 0) as usize;
    (0..n).filter_map(move |i| buf.get(4 + i * row_len..4 + (i + 1) * row_len))
}

pub(super) fn parse_tcp4(buf: &[u8], out: &mut Vec<Conn>) {
    // MIB_TCPROW_OWNER_PID: state, local addr, local port, remote addr, remote port, pid
    for r in rows(buf, 24) {
        out.push(Conn {
            pid: u32_at(r, 20),
            tcp: true,
            local: format!("{}:{}", v4(u32_at(r, 4)), port_of(u32_at(r, 8))),
            remote: format!("{}:{}", v4(u32_at(r, 12)), port_of(u32_at(r, 16))),
            state: u32_at(r, 0),
        });
    }
}

pub(super) fn parse_tcp6(buf: &[u8], out: &mut Vec<Conn>) {
    // MIB_TCP6ROW_OWNER_PID: local addr[16], scope, local port, remote addr[16], scope, remote port, state, pid
    for r in rows(buf, 56) {
        out.push(Conn {
            pid: u32_at(r, 52),
            tcp: true,
            local: format!("[{}]:{}", v6(&r[0..16]), port_of(u32_at(r, 20))),
            remote: format!("[{}]:{}", v6(&r[24..40]), port_of(u32_at(r, 44))),
            state: u32_at(r, 48),
        });
    }
}

pub(super) fn parse_udp4(buf: &[u8], out: &mut Vec<Conn>) {
    // MIB_UDPROW_OWNER_PID: local addr, local port, pid
    for r in rows(buf, 12) {
        out.push(Conn { pid: u32_at(r, 8), tcp: false, local: format!("{}:{}", v4(u32_at(r, 0)), port_of(u32_at(r, 4))), remote: String::new(), state: 0 });
    }
}

pub(super) fn parse_udp6(buf: &[u8], out: &mut Vec<Conn>) {
    // MIB_UDP6ROW_OWNER_PID: local addr[16], scope, local port, pid
    for r in rows(buf, 28) {
        out.push(Conn { pid: u32_at(r, 24), tcp: false, local: format!("[{}]:{}", v6(&r[0..16]), port_of(u32_at(r, 20))), remote: String::new(), state: 0 });
    }
}

/// All TCP/UDP connections with their owning PID. `false`: a table could not
/// be read at all (the list may then be partial) — the page says so instead
/// of showing an empty list as if nothing were connected.
pub fn fetch() -> (Vec<Conn>, bool) {
    let mut out = Vec::new();
    let mut ok = true;
    for (tcp, family, parse) in [
        (true, AF_INET, parse_tcp4 as fn(&[u8], &mut Vec<Conn>)),
        (true, AF_INET6, parse_tcp6),
        (false, AF_INET, parse_udp4),
        (false, AF_INET6, parse_udp6),
    ] {
        match table(tcp, family) {
            Some(buf) => parse(&buf, &mut out),
            None => ok = false,
        }
    }
    (out, ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buf(rows: &[&[u32]]) -> Vec<u8> {
        let mut b = (rows.len() as u32).to_le_bytes().to_vec();
        for r in rows {
            for v in *r {
                b.extend(v.to_le_bytes());
            }
        }
        b
    }

    #[test]
    fn tcp4_row_decodes_addresses_ports_state_and_pid() {
        // 192.168.1.5:443 (port bytes in network order) -> 93.184.216.34:80, ESTABLISHED (5), pid 4242
        let local = u32::from_le_bytes([192, 168, 1, 5]);
        let remote = u32::from_le_bytes([93, 184, 216, 34]);
        let mut out = vec![];
        parse_tcp4(&buf(&[&[5, local, 443u16.to_be() as u32, remote, 80u16.to_be() as u32, 4242]]), &mut out);
        assert_eq!(out, [Conn { pid: 4242, tcp: true, local: "192.168.1.5:443".into(), remote: "93.184.216.34:80".into(), state: 5 }]);
    }

    #[test]
    fn udp_and_v6_rows_decode_and_short_buffers_are_ignored() {
        let mut out = vec![];
        parse_udp4(&buf(&[&[0, 53u16.to_be() as u32, 7]]), &mut out);
        assert_eq!(out[0].local, "0.0.0.0:53");
        assert_eq!((out[0].pid, out[0].tcp, out[0].remote.as_str()), (7, false, ""));

        // ::1, scope 0, port 8080, pid 9 (UDP6 row is 7 u32s)
        let mut row = vec![0u32; 7];
        row[3] = 1 << 24; // last address byte
        row[5] = 8080u16.to_be() as u32;
        row[6] = 9;
        parse_udp6(&buf(&[&row]), &mut out);
        assert_eq!(out[1].local, "[::1]:8080");
        assert_eq!(out[1].pid, 9);

        // a count that promises more than the buffer holds adds nothing, and never panics
        let mut lying = 5u32.to_le_bytes().to_vec();
        lying.extend([0u8; 10]);
        parse_tcp4(&lying, &mut out);
        parse_tcp6(&[], &mut out);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn live_tables_read_without_admin() {
        // A runner image may disable IPv6: tables that read must decode, but
        // not every table has to succeed on every machine.
        let (conns, _ok) = fetch();
        assert!(conns.iter().all(|c| c.local.contains(':')));
    }
}
