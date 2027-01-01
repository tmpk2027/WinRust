//! Visible Wi-Fi networks without the location permission: Windows 11 (24H2+) answers
//! `WlanGetAvailableNetworkList` with ERROR_ACCESS_DENIED while location access is off for desktop apps, which
//! used to leave both Wi-Fi lists empty behind a "turn on location" note. `netsh wlan show networks mode=bssid`
//! was the fallback scan; on 24H2+ netsh is refused the same way, so the connected network is
//! cross-checked through the Network List Manager (`connected_networks`) and netsh only helps
//! where it still answers (older Windows, location on). Its labels are localized (a Chinese Windows prints
//! 身份验证 / 信号), so the parser reads the structure and the values, never the label text: an `SSID n :` header,
//! a signal value of the form `85%`, and an authentication value (`WPA2-Personal`, `WPA2-个人`, `开放式`, …)
//! followed by its encryption value (`CCMP`, `无`, …). Auth and cipher come back as the DOT11 numbers the WLAN
//! API itself reports, so callers map them onto their existing join logic unchanged.

/// One network of the fallback scan. `auth` / `cipher` are the DOT11_AUTH_ALGO_* / DOT11_CIPHER_ALGO_* values.
#[derive(Clone, Debug, PartialEq)]
pub struct ScanNet {
    pub ssid: String,
    pub quality: u32, // 0..=100, the strongest BSSID of this SSID
    pub auth: i32,
    pub cipher: i32,
    pub secure: bool,
}

/// Runs netsh hidden and parses its scan; empty when netsh fails, times out or sees nothing. Blocks for as long
/// as netsh takes (usually well under a second): call it from a worker thread, never from a window procedure.
pub fn scan() -> Vec<ScanNet> {
    parse(&run_netsh(&["wlan", "show", "networks", "mode=bssid"]))
}

/// The SSIDs the adapters are connected to right now, from `netsh wlan show interfaces`. On Windows 11
/// 24H2+ netsh is refused while location is off, exactly like the scan; `connected_networks` (NLM) is
/// the source that still answers then. Blocks like `scan`.
pub fn connected() -> Vec<String> {
    parse_interfaces(&run_netsh(&["wlan", "show", "interfaces"]))
}

pub use super::wlan_live::{connected_networks, guid_text, quality_of_rssi, same_guid, signal_quality};

fn run_netsh(args: &[&str]) -> String {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    let mut child = match std::process::Command::new(crate::launch::system_program("netsh.exe"))
        .args(args)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW: no console flashes over the panel
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return String::new(),
    };
    // a reader thread, so a full pipe never stalls netsh while this thread watches the clock
    let mut pipe = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = pipe.as_mut() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let t0 = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if t0.elapsed() < std::time::Duration::from_secs(6) => std::thread::sleep(std::time::Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }
    decode(&reader.join().unwrap_or_default())
}

/// Parses `netsh wlan show interfaces`: the SSID of every interface whose state is connected. The state
/// value is localized, so it is matched by its connected/disconnected words (disconnected first: several
/// locales spell it with the connected word inside); the `SSID` key itself is never localized.
pub fn parse_interfaces(text: &str) -> Vec<String> {
    // The state value alone, matched whole: other lines ("connection mode: auto-connect", a description
    // naming a connected-something) must not flip an interface to connected, and "connecting" /
    // "authenticating" is not connected yet. Disconnected spellings are checked first: several locales
    // spell them with the connected word inside.
    const OFF: &[&str] = &["DISCONNECTED", "CONNECTING", "AUTHENTICATING", "已断开连接", "已断开", "已中斷連線", "已中斷", "未连接", "未連線", "正在连接", "正在連線", "连接中", "連線中", "身份验证中", "驗證中", "ОТКЛЮЧЕНО", "ПОДКЛЮЧЕНИЕ", "DÉCONNECTÉ", "CONNEXION EN COURS", "DESCONECTADO", "CONECTANDO", "GETRENNT", "VERBINDUNG WIRD HERGESTELLT", "BAĞLI DEĞİL", "BAĞLANILIYOR", "ВІДКЛЮЧЕНО", "ПІДКЛЮЧЕННЯ", "切断", "接続中", "연결 끊김", "연결 중", "ODPOJENO", "PŘIPOJOVÁNÍ"];
    const ON: &[&str] = &["CONNECTED", "已连接", "已連線", "ПОДКЛЮЧЕНО", "CONNECTÉ", "CONECTADO", "VERBUNDEN", "BAĞLI", "ПІДКЛЮЧЕНО", "接続済み", "연결됨", "PŘIPOJENO"];
    // Profile labels, for a connected interface whose SSID line is empty (a hidden network): the profile
    // name is what the saved row carries, so the row can still be marked.
    const PROFILE: &[&str] = &["PROFILE", "配置文件", "設定檔", "ПРОФИЛЬ", "PROFIL", "PERFIL", "PROFİL", "ПРОФІЛЬ", "プロファイル", "프로필"];
    let mut out: Vec<String> = vec![];
    // One interface block at a time (blank-line separated), so the SSID counts wherever in the block it
    // sits and a state never leaks into the next adapter.
    let (mut on, mut ssid, mut profile) = (false, String::new(), String::new());
    let flush = |on: &mut bool, ssid: &mut String, profile: &mut String, out: &mut Vec<String>| {
        let name = if ssid.is_empty() { std::mem::take(profile) } else { std::mem::take(ssid) };
        profile.clear();
        if *on && !name.is_empty() && !out.iter().any(|s| s == &name) {
            out.push(name);
        }
        *on = false;
    };
    for line in text.lines() {
        if line.trim().is_empty() {
            flush(&mut on, &mut ssid, &mut profile, &mut out);
            continue;
        }
        // The separator is the first " : " (the SSID itself may contain colons); a fullwidth one too.
        let Some((key, value)) = line.split_once(" : ").or_else(|| line.split_once(':')).or_else(|| line.split_once('：')) else { continue };
        let (key, value) = (key.trim(), value.trim());
        // A new interface header starts a new block even with no blank line before it (netsh
        // sometimes runs blocks together); settle the previous interface first.
        const NAME: &[&str] = &["NAME", "名称", "名稱", "ИМЯ", "NOM", "NOMBRE", "AD", "ІМ'Я", "名前", "이름", "NÁZEV"];
        if NAME.iter().any(|n| key.eq_ignore_ascii_case(n)) {
            flush(&mut on, &mut ssid, &mut profile, &mut out);
            continue;
        }
        if key == "SSID" {
            ssid = value.to_string();
            continue;
        }
        if PROFILE.iter().any(|p| key.eq_ignore_ascii_case(p)) {
            profile = value.to_string();
            continue;
        }
        let up = value.to_ascii_uppercase();
        if OFF.iter().any(|w| up == *w) {
            on = false;
        } else if ON.iter().any(|w| up == *w) {
            on = true;
        }
    }
    flush(&mut on, &mut ssid, &mut profile, &mut out);
    out
}

/// netsh prints in the console (OEM) code page — GBK on a Chinese Windows — unless the console was switched to
/// UTF-8. Valid UTF-8 is taken as it is; anything else goes through the OEM page.
fn decode(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    use windows_sys::Win32::Globalization::{CP_OEMCP, MultiByteToWideChar};
    let mut wide = vec![0u16; bytes.len()]; // one unit per byte at most
    let n = unsafe { MultiByteToWideChar(CP_OEMCP, 0, bytes.as_ptr(), bytes.len() as i32, wide.as_mut_ptr(), wide.len() as i32) };
    String::from_utf16_lossy(&wide[..n.max(0) as usize])
}

/// The authentication value netsh prints, as a DOT11_AUTH_ALGO_* number; None when the value is not one.
/// The WPA family keeps its Latin name in every locale; only the Personal/Enterprise tail is translated.
fn auth_of(value: &str) -> Option<i32> {
    let v = value.trim();
    if v.len() > 40 {
        return None;
    }
    let up = v.to_ascii_uppercase();
    let personal = ["PERSONAL", "个人", "個人", "ЛИЧНАЯ", "PERSONNEL", "PESSOAL", "KIŞISEL", "KİŞİSEL", "OSOBISTA", "ОСОБИСТА", "パーソナル", "개인", "PERSONÁLNÍ", "OSOBNÍ"].iter().any(|w| up.contains(w));
    let enterprise = ["ENTERPRISE", "企业", "企業", "КОРПОРАТИВНАЯ", "ENTREPRISE", "EMPRESA", "KURUMSAL", "エンタープライズ", "엔터프라이즈"].iter().any(|w| up.contains(w));
    if up.contains("WPA3") {
        return Some(if personal || up.contains("SAE") { 9 } else if enterprise { 8 } else { 9 });
    }
    if up.contains("WPA2") {
        return Some(if personal { 7 } else if enterprise { 6 } else { 7 });
    }
    if up.contains("WPA") {
        return Some(if personal { 4 } else if enterprise { 3 } else { 4 });
    }
    if up.contains("OWE") {
        return Some(10);
    }
    // "Shared" (WEP shared key) and "Open", in the locales WinRust speaks
    if ["SHARED", "共享", "共用", "ОБЩАЯ", "PARTAGÉ", "COMPARTIDA", "COMPARTILHADA", "GEMEINSAM", "PAYLAŞILAN", "СПІЛЬНА", "共有", "공유"].iter().any(|w| up.contains(w)) {
        return Some(2);
    }
    if ["OPEN", "开放", "開啟", "开放式", "ОТКРЫТАЯ", "OUVERT", "ABIERTA", "ABERTA", "OFFEN", "AÇIK", "ВІДКРИТА", "オープン", "열기", "OTEVŘENÁ"].iter().any(|w| up.contains(w)) {
        return Some(1);
    }
    None
}

/// The encryption value netsh prints right after the authentication one, as a DOT11_CIPHER_ALGO_* number.
fn cipher_of(value: &str) -> i32 {
    let up = value.trim().to_ascii_uppercase();
    if up.contains("TKIP") {
        2
    } else if up.contains("GCMP") {
        8
    } else if up.contains("CCMP") || up.contains("AES") {
        4
    } else if up.contains("WEP") {
        257
    } else {
        0 // "None" / 无 / 無 / Нет / Aucun / …: no encryption
    }
}

/// How joinable an auth is with just a password (or none): a transition-mode AP heard as both WPA2-Personal and
/// WPA3-Enterprise keeps the entry the user can actually join.
fn join_rank(auth: i32) -> i32 {
    match auth {
        1 | 10 => 5,
        9 => 4,
        7 => 3,
        4 => 2,
        2 => 1,
        _ => 0,
    }
}

/// Parses `netsh wlan show networks mode=bssid` output in any locale. One entry per SSID (strongest BSSID wins),
/// strongest first. A hidden SSID (empty name) is skipped: it cannot be joined by name from a list.
pub fn parse(text: &str) -> Vec<ScanNet> {
    let mut out: Vec<ScanNet> = vec![];
    // the SSID block being read: (name, quality, auth, cipher, ad-hoc)
    let mut cur: Option<(String, u32, Option<i32>, i32, bool)> = None;
    let mut want_cipher = false; // the line after the authentication value is the encryption value
    let flush = |cur: &mut Option<(String, u32, Option<i32>, i32, bool)>, out: &mut Vec<ScanNet>| {
        if let Some((ssid, quality, auth, cipher, adhoc)) = cur.take() {
            if ssid.is_empty() || adhoc {
                return;
            }
            let auth = auth.unwrap_or(if cipher == 0 { 1 } else { 0 });
            let net = ScanNet { ssid, quality, auth, cipher, secure: !(auth == 1 && cipher == 0) };
            match out.iter_mut().find(|o| o.ssid == net.ssid) {
                Some(o) if (join_rank(net.auth), net.quality) > (join_rank(o.auth), o.quality) => {
                    let q = o.quality.max(net.quality);
                    *o = net;
                    o.quality = q;
                }
                Some(o) => o.quality = o.quality.max(net.quality),
                None => out.push(net),
            }
        }
    };
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':').or_else(|| line.split_once('：')) else { continue };
        let (key, value) = (key.trim(), value.trim());
        // "SSID 1" / "SSID 12": the one header netsh does not localize, and the SSID itself may contain colons
        let ssid_head = key.strip_prefix("SSID").is_some_and(|rest| !rest.is_empty() && rest.trim().bytes().all(|b| b.is_ascii_digit()));
        if ssid_head {
            flush(&mut cur, &mut out);
            cur = Some((value.to_string(), 0, None, 0, false));
            want_cipher = false;
            continue;
        }
        let Some((_, quality, auth, cipher, adhoc)) = cur.as_mut() else { continue };
        if want_cipher {
            *cipher = cipher_of(value);
            want_cipher = false;
            continue;
        }
        if let Some(pct) = value.strip_suffix('%') {
            if let Ok(q) = pct.trim().parse::<u32>() {
                *quality = (*quality).max(q.min(100));
                continue;
            }
        }
        if ["AD HOC", "AD-HOC", "临时", "臨時", "ВРЕМЕННАЯ"].iter().any(|w| value.to_ascii_uppercase().contains(w)) && auth.is_none() {
            *adhoc = true;
            continue;
        }
        if auth.is_none() {
            if let Some(a) = auth_of(value) {
                *auth = Some(a);
                want_cipher = true;
            }
        }
    }
    flush(&mut cur, &mut out);
    out.sort_by_key(|n| std::cmp::Reverse(n.quality));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: &str = "\
Interface name : Wi-Fi
There are 4 networks currently visible.

SSID 1 : HomeNet
    Network type            : Infrastructure
    Authentication          : WPA2-Personal
    Encryption              : CCMP
    BSSID 1                 : aa:bb:cc:dd:ee:01
         Signal             : 85%
         Radio type         : 802.11ac
         Channel            : 36
    BSSID 2                 : aa:bb:cc:dd:ee:02
         Signal             : 40%

SSID 2 : Cafe:Free
    Network type            : Infrastructure
    Authentication          : Open
    Encryption              : None
    BSSID 1                 : 11:22:33:44:55:66
         Signal             : 62%

SSID 3 : CorpNet
    Network type            : Infrastructure
    Authentication          : WPA2-Enterprise
    Encryption              : CCMP
    BSSID 1                 : 11:22:33:44:55:77
         Signal             : 70%

SSID 4 :
    Network type            : Infrastructure
    Authentication          : WPA3-Personal
    Encryption              : CCMP
    BSSID 1                 : 11:22:33:44:55:88
         Signal             : 90%
";

    const ZH: &str = "\
接口名称 : WLAN
当前有 3 个网络可见。

SSID 1 : 佬的家里
    网络类型            : 基础结构
    身份验证            : WPA2-个人
    加密                : CCMP
    BSSID 1                 : aa:bb:cc:dd:ee:01
         信号             : 88%
         无线电类型         : 802.11ax
         频道            : 149

SSID 2 : 咖啡店
    网络类型            : 基础结构
    身份验证            : 开放式
    加密                : 无
    BSSID 1                 : 11:22:33:44:55:66
         信号             : 55%

SSID 3 : 新路由器
    网络类型            : 基础结构
    身份验证            : WPA3-个人
    加密                : CCMP
    BSSID 1                 : 11:22:33:44:55:99
         信号             : 71%
";

    #[test]
    fn english_netsh_parses_by_structure() {
        let nets = parse(EN);
        let got: Vec<_> = nets.iter().map(|n| (n.ssid.as_str(), n.quality, n.auth, n.cipher, n.secure)).collect();
        // strongest BSSID of HomeNet, the colon inside "Cafe:Free" kept, the hidden SSID skipped
        assert_eq!(got, [("HomeNet", 85, 7, 4, true), ("CorpNet", 70, 6, 4, true), ("Cafe:Free", 62, 1, 0, false)]);
    }

    #[test]
    fn chinese_netsh_parses_by_structure() {
        let nets = parse(ZH);
        let got: Vec<_> = nets.iter().map(|n| (n.ssid.as_str(), n.quality, n.auth, n.cipher, n.secure)).collect();
        assert_eq!(got, [("佬的家里", 88, 7, 4, true), ("新路由器", 71, 9, 4, true), ("咖啡店", 55, 1, 0, false)]);
    }

    #[test]
    fn traditional_chinese_netsh_parses_by_structure() {
        let text = "介面名稱 : WLAN\nSSID 1 : 家裡\n    網路類型 : 基礎結構\n    身份驗證 : WPA2-個人\n    加密 : CCMP\n    BSSID 1 : aa:bb\n         訊號 : 77%\nSSID 2 : 免費\n    身份驗證 : 開啟\n    加密 : 無\n         訊號 : 41%\n";
        let nets = parse(text);
        let got: Vec<_> = nets.iter().map(|n| (n.ssid.as_str(), n.quality, n.auth, n.secure)).collect();
        assert_eq!(got, [("家裡", 77, 7, true), ("免費", 41, 1, false)]);
    }

    #[test]
    fn wep_and_owe_and_garbage() {
        let text = "SSID 1 : Old\n    Authentication : Open\n    Encryption : WEP\n    BSSID 1 : aa:bb\n         Signal : 30%\nSSID 2 : Enhanced\n    Authentication : OWE\n    Encryption : CCMP\n         Signal : 50%\nnot a netsh line at all\n";
        let nets = parse(text);
        assert_eq!(nets.len(), 2);
        assert_eq!((nets[0].ssid.as_str(), nets[0].auth, nets[0].cipher, nets[0].secure), ("Enhanced", 10, 4, true));
        assert_eq!((nets[1].ssid.as_str(), nets[1].auth, nets[1].cipher, nets[1].secure), ("Old", 1, 257, true));
        assert!(parse("").is_empty());
        assert!(parse("SSID 1 : X\n").iter().all(|n| n.quality == 0));
    }

    #[test]
    fn transition_mode_keeps_the_joinable_entry() {
        // the same SSID heard as enterprise on one BSS and personal on another: the password one wins the row
        let text = "SSID 1 : Mixed\n    Authentication : WPA3-Enterprise\n    Encryption : CCMP\n         Signal : 90%\nSSID 2 : Mixed\n    Authentication : WPA2-Personal\n    Encryption : CCMP\n         Signal : 60%\n";
        let nets = parse(text);
        assert_eq!(nets.len(), 1);
        assert_eq!((nets[0].auth, nets[0].quality), (7, 90));
    }

    #[test]
    fn interfaces_report_only_connected_ssids() {
        let en = "Name : Wi-Fi\n State : connected\n SSID : HomeNet\n BSSID : aa:bb\n Signal : 85%\nName : Wi-Fi 2\n State : disconnected\n SSID : OldNet\n";
        assert_eq!(parse_interfaces(en), ["HomeNet"]);
        let zh = "名称 : WLAN\n 状态 : 已连接\n SSID : 家里\n BSSID : aa:bb\n 信号 : 88%\n名称 : WLAN 2\n 状态 : 已断开连接\n SSID : 旧网\n";
        assert_eq!(parse_interfaces(zh), ["家里"]);
        assert!(parse_interfaces("").is_empty());
    }

    #[test]
    fn interfaces_need_the_whole_state_and_keep_blocks_apart() {
        // a full Chinese block: the connection-mode line must not read as a state, the SSID keeps its colon
        let zh = "名称 : WLAN\n 描述 : 某网卡\n 状态 : 已连接\n SSID : 家里:5G\n BSSID : aa:bb\n 连接模式 : 自动连接\n 配置文件 : 家里:5G\n\n名称 : WLAN 2\n 状态 : 正在连接\n SSID : 邻居\n\n名称 : WLAN 3\n 状态 : 已断开连接\n SSID : 旧网\n";
        assert_eq!(parse_interfaces(zh), ["家里:5G"]);
        // SSID before the state, and a hidden network named only by its profile
        let odd = "SSID : Early\n State : connected\n\nName : Wi-Fi\n State : connected\n SSID :\n Profile : HiddenHome\n";
        assert_eq!(parse_interfaces(odd), ["Early", "HiddenHome"]);
        // authenticating is not connected, however far it got
        assert!(parse_interfaces("Name : Wi-Fi\n State : authenticating\n SSID : Almost\n").is_empty());
    }
}
