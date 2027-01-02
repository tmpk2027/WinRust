//! Remote Desktop preflight: flipping `fDenyTSConnections` alone is not "Remote Desktop
//! works" — a Home edition cannot host it, the TermService may be stopped/disabled, the
//! firewall may block 3389, and NLA may be off. Turning it on first reads all four and
//! asks with the findings and the risk spelled out; nothing is changed silently.

use super::*;

const RDP_TCP: &str = r"SYSTEM\CurrentControlSet\Control\Terminal Server\WinStations\RDP-Tcp";
const FW_RULES: &str = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";
const NT: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Preflight {
    pub home_edition: bool,      // Windows Home cannot host Remote Desktop
    pub service_running: bool,   // TermService
    pub service_known: bool,     // false: could not be read at all
    pub firewall_open: bool,     // an active inbound Remote Desktop rule
    pub nla_on: bool,            // Network Level Authentication
}

/// One firewall rule value: an active inbound Remote Desktop rule.
pub(crate) fn fw_rule_open(rule: &str) -> bool {
    let r = rule.to_ascii_lowercase();
    r.contains("remotedesktop") && r.contains("active=true") && r.contains("dir=in")
}

/// Home editions report EditionID "Core"/"CoreSingleLanguage"/"CoreCountrySpecific".
pub(crate) fn home_edition(edition: Option<&str>) -> bool {
    edition.is_some_and(|e| e.to_ascii_lowercase().starts_with("core"))
}

fn preflight() -> Preflight {
    let state = winrust_common::svc::state("TermService");
    Preflight {
        home_edition: home_edition(sys::string(HKEY_LOCAL_MACHINE, NT, "EditionID").as_deref()),
        service_running: state == Some(4), // SERVICE_RUNNING
        service_known: state.is_some(),
        firewall_open: sys::value_names(HKEY_LOCAL_MACHINE, FW_RULES)
            .iter()
            .filter_map(|n| sys::string_long(HKEY_LOCAL_MACHINE, FW_RULES, n))
            .any(|r| fw_rule_open(&r)),
        nla_on: sys::dword(HKEY_LOCAL_MACHINE, RDP_TCP, "UserAuthentication").unwrap_or(1) != 0,
    }
}

/// The confirmation text: every finding named, plus the risk of opening the door.
pub(crate) fn confirm_text(p: &Preflight) -> String {
    let mut lines = vec![t!(
        "Включить удалённый рабочий стол? К этому компьютеру смогут подключаться по сети с именем и паролем — слабый пароль будет подбирать весь интернет, если порт открыт наружу.",
        "Turn on Remote Desktop? This PC will accept network sign-ins with a user name and password — a weak password gets guessed at if the port is reachable from the internet.",
        zh: "要开启远程桌面吗？此电脑将接受通过网络用用户名和密码登录——如果端口暴露在互联网上，弱密码会被反复猜测。",
        tw: "要開啟遠端桌面嗎？此電腦將接受透過網路用使用者名稱和密碼登入——如果連接埠暴露在網際網路上，弱密碼會被反覆猜測。"
    ).to_string()];
    if p.home_edition {
        lines.push(t!("• Эта редакция Windows (Домашняя) не может принимать подключения удалённого рабочего стола: переключатель запишется, но подключиться не получится.", "• This Windows edition (Home) cannot host Remote Desktop: the switch will be written, but nobody will be able to connect.", zh: "• 此 Windows 版本（家庭版）无法作为远程桌面主机：开关会写入，但没人能连进来。", tw: "• 此 Windows 版本（家用版）無法作為遠端桌面主機：開關會寫入，但沒人能連進來。").into());
    }
    if !p.service_known {
        lines.push(t!("• Службу удалённых рабочих столов (TermService) прочитать не удалось: неизвестно, запущена ли она.", "• The Remote Desktop service (TermService) could not be read: whether it runs is unknown.", zh: "• 无法读取远程桌面服务（TermService）：不知道它是否在运行。", tw: "• 無法讀取遠端桌面服務（TermService）：不知道它是否在執行。").into());
    } else if !p.service_running {
        lines.push(t!("• Служба удалённых рабочих столов (TermService) сейчас не запущена: подключение заработает, только когда служба запустится.", "• The Remote Desktop service (TermService) is not running now: connections work only once it starts.", zh: "• 远程桌面服务（TermService）当前未运行：服务启动后才能连接。", tw: "• 遠端桌面服務（TermService）目前未執行：服務啟動後才能連線。").into());
    }
    if !p.firewall_open {
        lines.push(t!("• В брандмауэре нет включённого входящего правила удалённого рабочего стола: подключения, скорее всего, будут блокироваться, пока правило не включат.", "• The firewall has no enabled inbound Remote Desktop rule: connections will most likely be blocked until one is enabled.", zh: "• 防火墙没有启用的远程桌面入站规则：在启用规则前，连接很可能会被拦截。", tw: "• 防火牆沒有啟用的遠端桌面輸入規則：在啟用規則前，連線很可能會被攔截。").into());
    }
    if !p.nla_on {
        lines.push(t!("• Проверка подлинности на уровне сети (NLA) выключена: экран входа виден до проверки пароля, это менее безопасно.", "• Network Level Authentication (NLA) is off: the sign-in screen shows before the password is checked, which is less safe.", zh: "• 网络级身份验证（NLA）已关闭：密码验证前就能看到登录屏幕，较不安全。", tw: "• 網路層級驗證（NLA）已關閉：密碼驗證前就能看到登入畫面，較不安全。").into());
    }
    lines.join("\n\n")
}

/// Turning Remote Desktop on: preflight + risk confirmation first. Turning it off is direct.
/// Some(message) for the bottom bar, like the other admin switches.
pub(crate) fn toggle(on_now: bool) -> Option<String> {
    if on_now {
        return super::admin_opts::remote(false);
    }
    let p = preflight();
    use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MessageBoxW};
    let (text, title) = (wide(&confirm_text(&p)), wide(t!("Удалённый рабочий стол", "Remote Desktop", zh: "远程桌面", tw: "遠端桌面")));
    let flags = MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST;
    if unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), flags) } != IDYES {
        return Some(t!("Удалённый рабочий стол не включён.", "Remote Desktop was not turned on.", zh: "远程桌面未开启。", tw: "遠端桌面未開啟。").into());
    }
    super::admin_opts::remote(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firewall_rule_must_be_active_inbound_and_remote_desktop() {
        assert!(fw_rule_open("v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=3389|Name=@FirewallAPI.dll,-28752|Desc=RemoteDesktop"));
        assert!(!fw_rule_open("Active=FALSE|Dir=In|Name=RemoteDesktop"));
        assert!(!fw_rule_open("Active=TRUE|Dir=Out|Name=RemoteDesktop"));
        assert!(!fw_rule_open("Active=TRUE|Dir=In|Name=FileSharing"));
    }

    #[test]
    fn home_editions_are_named() {
        assert!(home_edition(Some("Core")));
        assert!(home_edition(Some("CoreSingleLanguage")));
        assert!(!home_edition(Some("Professional")));
        assert!(!home_edition(None));
    }

    #[test]
    fn confirmation_names_every_problem_and_the_risk() {
        let bad = Preflight { home_edition: true, service_running: false, service_known: true, firewall_open: false, nla_on: false };
        let text = confirm_text(&bad);
        assert!(text.contains("Домашняя") && text.contains("TermService") && text.contains("брандмауэре") && text.contains("NLA"));
        let good = Preflight { home_edition: false, service_running: true, service_known: true, firewall_open: true, nla_on: true };
        let text = confirm_text(&good);
        assert!(!text.contains('•')); // nothing to warn about but the risk itself
        assert!(text.contains("паролем"));
    }
}
