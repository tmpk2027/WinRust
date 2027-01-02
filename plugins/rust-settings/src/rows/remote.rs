//! Remote Desktop, closed loop: flipping `fDenyTSConnections` alone is not
//! "Remote Desktop works" — a Home edition cannot host it, TermService may
//! be stopped/disabled, the firewall may block the listening port (3389
//! unless `PortNumber` says otherwise), NLA may be off, group policy may
//! deny connections over the switch, and the account may be in neither
//! Administrators nor Remote Desktop Users. The status row under the
//! switch says which of these holds, so "on but blocked" is never drawn
//! as plain on.
//! Turning it on first reads all four and asks with the findings and the
//! risk spelled out; the elevated helper then writes the switch, turns NLA
//! on, enables the existing Remote Desktop firewall rules, un-disables and
//! starts TermService, and reads every part back. Still not connectable
//! (Home, no rule, service would not start) is reported as exactly that,
//! never as success. Turning it off only closes the switch.

use super::*;

const RDP_TCP: &str = r"SYSTEM\CurrentControlSet\Control\Terminal Server\WinStations\RDP-Tcp";
const FW_RULES: &str = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";
const NT: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
const POLICY: &str = r"SOFTWARE\Policies\Microsoft\Windows NT\Terminal Services";

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Preflight {
    pub home_edition: bool,      // Windows Home cannot host Remote Desktop
    pub service_running: bool,   // TermService
    pub service_known: bool,     // false: could not be read at all
    pub service_disabled: bool,  // start type disabled: it will not start by itself
    pub firewall_open: bool,     // an active inbound rule for the listening port
    pub nla_on: bool,            // Network Level Authentication
    pub policy_deny: bool,       // group policy fDenyTSConnections=1 overrides the switch
    pub port: u32,               // RDP-Tcp PortNumber, 3389 unless customised
    pub user_allowed: Option<bool>, // this account is in Administrators or Remote Desktop Users; None: unreadable
}

/// The listening port as stored; missing or out of range is the default.
pub(crate) fn port_of(value: Option<u32>) -> u32 {
    value.filter(|v| (1..=65535).contains(v)).unwrap_or(3389)
}

/// Group policy denies connections when its fDenyTSConnections is 1,
/// whatever the switch itself says.
pub(crate) fn policy_denies(value: Option<u32>) -> bool {
    value == Some(1)
}

/// Is this firewall rule one of Windows' Remote Desktop rules? The stored
/// string names it by resource id (`Name=@FirewallAPI.dll,-28752` TCP,
/// `-28753` UDP), service (`Svc=TermService`) or port — rarely by the words
/// "RemoteDesktop", which the old check required and so never matched.
pub(crate) fn fw_rule_is_rdp(rule: &str, port: u32) -> bool {
    let r = rule.to_ascii_lowercase();
    // a rule pinned to the old port does not open a customised one; the
    // service/resource-id rules follow TermService wherever it listens
    r.contains("svc=termservice") || r.contains(&format!("lport={port}"))
        || r.contains("@firewallapi.dll,-28752") || r.contains("@firewallapi.dll,-28753")
        || r.contains("remotedesktop")
}

/// One firewall rule value: an active, allowing, inbound Remote Desktop rule.
pub(crate) fn fw_rule_open(rule: &str, port: u32) -> bool {
    let r = rule.to_ascii_lowercase();
    fw_rule_is_rdp(rule, port) && r.contains("active=true") && r.contains("dir=in") && r.contains("action=allow")
}

/// The same rule with Active=TRUE (everything else byte-identical).
pub(crate) fn fw_rule_enabled(rule: &str) -> String {
    let lower = rule.to_ascii_lowercase();
    match lower.find("active=") {
        Some(at) => {
            let rest = &rule[at + 7..];
            let end = rest.find('|').unwrap_or(rest.len());
            format!("{}Active=TRUE{}", &rule[..at], &rest[end..])
        }
        None => format!("{rule}|Active=TRUE"),
    }
}

/// Home editions report EditionID "Core"/"CoreSingleLanguage"/"CoreCountrySpecific".
pub(crate) fn home_edition(edition: Option<&str>) -> bool {
    edition.is_some_and(|e| e.to_ascii_lowercase().starts_with("core"))
}

/// This account may sign in over Remote Desktop: a member of
/// Administrators or of Remote Desktop Users. The linked (elevated)
/// token is checked too, so a filtered admin token is not a false
/// "not allowed". None when Windows would not answer at all.
fn user_allowed() -> Option<bool> {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        CheckTokenMembership, CreateWellKnownSid, GetTokenInformation, TOKEN_LINKED_TOKEN,
        TOKEN_QUERY, TokenLinkedToken, WinBuiltinAdministratorsSid,
        WinBuiltinRemoteDesktopUsersSid,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut tokens = vec![token];
        let mut linked = TOKEN_LINKED_TOKEN { LinkedToken: std::ptr::null_mut() };
        let mut len = 0u32;
        if GetTokenInformation(token, TokenLinkedToken, &mut linked as *mut _ as _, size_of::<TOKEN_LINKED_TOKEN>() as u32, &mut len) != 0
            && !linked.LinkedToken.is_null() {
            tokens.push(linked.LinkedToken);
        }
        let mut answer = None;
        for kind in [WinBuiltinAdministratorsSid, WinBuiltinRemoteDesktopUsersSid] {
            let mut sid = [0u8; 68];
            let mut size = sid.len() as u32;
            if CreateWellKnownSid(kind, std::ptr::null_mut(), sid.as_mut_ptr() as _, &mut size) == 0 {
                continue;
            }
            for &t in &tokens {
                let mut member = 0i32;
                if CheckTokenMembership(t, sid.as_mut_ptr() as _, &mut member) != 0 {
                    answer = Some(answer.unwrap_or(false) || member != 0);
                }
            }
        }
        for t in tokens {
            CloseHandle(t);
        }
        answer
    }
}

pub(crate) fn preflight_now() -> Preflight {
    let state = winrust_common::svc::state("TermService");
    let port = port_of(sys::dword(HKEY_LOCAL_MACHINE, RDP_TCP, "PortNumber"));
    Preflight {
        home_edition: home_edition(sys::string(HKEY_LOCAL_MACHINE, NT, "EditionID").as_deref()),
        service_running: state == Some(4), // SERVICE_RUNNING
        service_known: state.is_some(),
        service_disabled: winrust_common::svc::start_mode("TermService") == Some("disabled"),
        firewall_open: sys::value_names(HKEY_LOCAL_MACHINE, FW_RULES)
            .iter()
            .filter_map(|n| sys::string_long(HKEY_LOCAL_MACHINE, FW_RULES, n))
            .any(|r| fw_rule_open(&r, port)),
        nla_on: sys::dword(HKEY_LOCAL_MACHINE, RDP_TCP, "UserAuthentication").unwrap_or(1) != 0,
        policy_deny: policy_denies(sys::dword(HKEY_LOCAL_MACHINE, POLICY, "fDenyTSConnections")),
        port,
        user_allowed: user_allowed(),
    }
}

/// Everything that still blocks a connection, named one by one.
pub(crate) fn blockers(p: &Preflight) -> Vec<String> {
    let mut why: Vec<String> = vec![];
    if p.policy_deny {
        why.push(t!("组策略禁止远程桌面连接，开关写了也会被策略盖掉", "group policy denies Remote Desktop connections and overrides the switch", zh: "组策略禁止远程桌面连接，开关写了也会被策略盖掉", tw: "群組原則禁止遠端桌面連線，開關寫了也會被原則蓋掉", uk: "групова політика забороняє підключення віддаленого робочого столу й перекриває перемикач").into());
    }
    if p.home_edition {
        why.push(t!("此 Windows 版本（家庭版）不能作为远程桌面主机", "this Windows edition (Home) cannot host Remote Desktop", zh: "此 Windows 版本（家庭版）不能作为远程桌面主机", tw: "此 Windows 版本（家用版）不能作為遠端桌面主機", uk: "ця редакція Windows (Домашня) не може приймати підключення").into());
    }
    if !p.service_known || !p.service_running {
        why.push(t!("远程桌面服务（TermService）没有运行起来", "the Remote Desktop service (TermService) is not running", zh: "远程桌面服务（TermService）没有运行起来", tw: "遠端桌面服務（TermService）沒有執行起來", uk: "служба віддалених робочих столів (TermService) не запущена").into());
    }
    if !p.firewall_open {
        why.push(tf!("防火墙没有启用的远程桌面入站规则（端口 {}）", "the firewall has no enabled inbound Remote Desktop rule (port {})", zh: "防火墙没有启用的远程桌面入站规则（端口 {}）", tw: "防火牆沒有啟用的遠端桌面輸入規則（連接埠 {}）", uk: "у брандмауері немає увімкненого вхідного правила віддаленого робочого столу (порт {})", p.port));
    }
    if !p.nla_on {
        why.push(t!("网络级身份验证（NLA）没能打开", "Network Level Authentication (NLA) could not be turned on", zh: "网络级身份验证（NLA）没能打开", tw: "網路層級驗證（NLA）沒能開啟", uk: "перевірку автентичності на рівні мережі (NLA) не вдалося увімкнути").into());
    }
    if p.user_allowed == Some(false) {
        why.push(t!("当前帐户不在管理员组、也不在「远程桌面用户」组里，用这个帐户连不进来", "this account is in neither Administrators nor Remote Desktop Users, so it cannot sign in remotely", zh: "当前帐户不在管理员组、也不在「远程桌面用户」组里，用这个帐户连不进来", tw: "目前帳戶不在系統管理員群組、也不在「遠端桌面使用者」群組裡，用這個帳戶連不進來", uk: "цей обліковий запис не входить ані до адміністраторів, ані до користувачів віддаленого робочого столу, тож підключитися ним не вийде").into());
    }
    why
}

/// The status line under the switch, as the switch and the blockers stand.
pub(crate) fn status_text(on: bool, p: &Preflight) -> String {
    if !on {
        return if p.policy_deny {
            t!("已关闭，组策略也禁止连接", "Off, and group policy also denies connections", zh: "已关闭，组策略也禁止连接", tw: "已關閉，群組原則也禁止連線", uk: "Вимкнено, групова політика також забороняє підключення").into()
        } else {
            t!("已关闭", "Off", zh: "已关闭", tw: "已關閉", uk: "Вимкнено").into()
        };
    }
    let why = blockers(p);
    if why.is_empty() {
        tf!("可连接（端口 {}）", "Connectable (port {})", zh: "可连接（端口 {}）", tw: "可連線（連接埠 {}）", uk: "Можна підключитися (порт {})", p.port)
    } else {
        blocked_text(p)
    }
}

/// The status line for the row, read live.
pub(crate) fn status_now() -> String {
    let on = sys::dword(HKEY_LOCAL_MACHINE, TERMINAL_KEY, "fDenyTSConnections").unwrap_or(1) == 0;
    status_text(on, &preflight_now())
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
    } else if p.service_disabled {
        lines.push(t!("• Служба удалённых рабочих столов (TermService) отключена: её запуск будет разрешён и служба запущена.", "• The Remote Desktop service (TermService) is disabled: it will be un-disabled and started.", zh: "• 远程桌面服务（TermService）已被禁用：将解除禁用并启动它。", tw: "• 遠端桌面服務（TermService）已被停用：將解除停用並啟動它。").into());
    } else if !p.service_running {
        lines.push(t!("• Служба удалённых рабочих столов (TermService) сейчас не запущена: она будет запущена.", "• The Remote Desktop service (TermService) is not running now: it will be started.", zh: "• 远程桌面服务（TermService）当前未运行：将启动它。", tw: "• 遠端桌面服務（TermService）目前未執行：將啟動它。").into());
    }
    if !p.firewall_open {
        lines.push(t!("• В брандмауэре нет включённого входящего правила удалённого рабочего стола: существующее правило будет включено; если правила нет вовсе, подключения останутся заблокированы и это будет сказано.", "• The firewall has no enabled inbound Remote Desktop rule: the existing rule will be enabled; if there is no rule at all, connections stay blocked and that will be said.", zh: "• 防火墙没有启用的远程桌面入站规则：将启用现有的规则；如果根本没有规则，连接仍会被拦截，并会明确说明。", tw: "• 防火牆沒有啟用的遠端桌面輸入規則：將啟用現有的規則；如果根本沒有規則，連線仍會被攔截，並會明確說明。").into());
    }
    if !p.nla_on {
        lines.push(t!("• Проверка подлинности на уровне сети (NLA) выключена и будет включена: без неё экран входа виден до проверки пароля.", "• Network Level Authentication (NLA) is off and will be turned on: without it the sign-in screen shows before the password is checked.", zh: "• 网络级身份验证（NLA）已关闭，将把它打开：不开的话密码验证前就能看到登录屏幕。", tw: "• 網路層級驗證（NLA）已關閉，將把它開啟：不開的話密碼驗證前就能看到登入畫面。").into());
    }
    if p.policy_deny {
        lines.push(t!("• Групповая политика запрещает подключения удалённого рабочего стола: переключатель запишется, но политика его перекроет, подключиться не получится.", "• Group policy denies Remote Desktop connections: the switch will be written, but the policy overrides it and nobody will be able to connect.", zh: "• 组策略禁止远程桌面连接：开关会写入，但会被策略盖掉，没人能连进来。", tw: "• 群組原則禁止遠端桌面連線：開關會寫入，但會被原則蓋掉，沒人能連進來。", uk: "• Групова політика забороняє підключення віддаленого робочого столу: перемикач запишеться, але політика його перекриє.").into());
    }
    if p.user_allowed == Some(false) {
        lines.push(t!("• Эта учётная запись не входит ни в администраторы, ни в «Пользователи удалённого рабочего стола»: этим аккаунтом подключиться не получится, пока его не добавят в группу.", "• This account is in neither Administrators nor Remote Desktop Users: it cannot sign in remotely until it is added to one of those groups.", zh: "• 当前帐户不在管理员组、也不在「远程桌面用户」组里：不加入其中一个组，这个帐户连不进来。", tw: "• 目前帳戶不在系統管理員群組、也不在「遠端桌面使用者」群組裡：不加入其中一個群組，這個帳戶連不進來。", uk: "• Цей обліковий запис не входить ані до адміністраторів, ані до користувачів віддаленого робочого столу: підключитися ним не вийде, доки його не додадуть до групи.").into());
    }
    if p.port != 3389 {
        lines.push(tf!("• Порт подключения нестандартный: {}. Подключаться нужно на этот порт, и правило брандмауэра должно открывать именно его.", "• The listening port is customised: {}. Connections must use that port, and the firewall rule must open that port.", zh: "• 监听端口是自定义的：{}。连接时要用这个端口，防火墙规则也要放行这个端口。", tw: "• 監聽連接埠是自訂的：{}。連線時要用這個連接埠，防火牆規則也要放行這個連接埠。", uk: "• Порт підключення нестандартний: {}. Підключатися треба на цей порт, і правило брандмауера має відкривати саме його.", p.port));
    }
    lines.join("\n\n")
}

/// Why it still cannot be connected to, after the switch was written.
pub(crate) fn blocked_text(p: &Preflight) -> String {
    let why = blockers(p).join(t!("；", "; ", zh: "；", tw: "；", uk: "; "));
    tf!("远程桌面开关已写入，但还连不上：{why}。没有假装成功", "The Remote Desktop switch is written, but it cannot be connected to yet: {why}. Nothing is faked as done", zh: "远程桌面开关已写入，但还连不上：{why}。没有假装成功", tw: "遠端桌面開關已寫入，但還連不上：{why}。沒有假裝成功", uk: "Перемикач віддаленого робочого столу записано, але підключитися ще не можна: {why}. Успіх не підроблено")
}

/// The elevated half of turning it on: switch + NLA + firewall rules +
/// service, each read back. 0 = connectable as far as this PC decides,
/// 3 = written but still blocked (blocked_text names why), 1 = not written.
pub(crate) fn apply_on() -> i32 {
    let wrote = sys::set_hklm_dword(TERMINAL_KEY, "fDenyTSConnections", 0)
        && sys::dword(HKEY_LOCAL_MACHINE, TERMINAL_KEY, "fDenyTSConnections") == Some(0);
    if !wrote {
        return 1;
    }
    let _ = sys::set_hklm_dword(RDP_TCP, "UserAuthentication", 1); // NLA on; read back in preflight
    let port = port_of(sys::dword(HKEY_LOCAL_MACHINE, RDP_TCP, "PortNumber"));
    for name in sys::value_names(HKEY_LOCAL_MACHINE, FW_RULES) {
        if let Some(rule) = sys::string_long(HKEY_LOCAL_MACHINE, FW_RULES, &name) {
            // only an allow/inbound rule is enabled: activating a Block rule would block harder
            let r = rule.to_ascii_lowercase();
            if fw_rule_is_rdp(&rule, port) && r.contains("action=allow") && r.contains("dir=in") && !fw_rule_open(&rule, port) {
                let _ = sys::set_hklm_string(FW_RULES, &name, &fw_rule_enabled(&rule));
            }
        }
    }
    if winrust_common::svc::start_mode("TermService") == Some("disabled") {
        let _ = winrust_common::svc::set_start("TermService", "demand");
    }
    if winrust_common::svc::state("TermService") != Some(4) {
        let _ = winrust_common::svc::start("TermService");
        for _ in 0..20 {
            if winrust_common::svc::state("TermService") == Some(4) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }
    let p = preflight_now();
    i32::from(!blockers(&p).is_empty()) * 3
}

const TERMINAL_KEY: &str = r"SYSTEM\CurrentControlSet\Control\Terminal Server";

/// Turning Remote Desktop on: preflight + risk confirmation first. Turning it off is direct.
/// Some(message) for the bottom bar, like the other admin switches.
pub(crate) fn toggle(on_now: bool) -> Option<String> {
    if on_now {
        return super::admin_opts::remote(false);
    }
    let p = preflight_now();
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
        assert!(fw_rule_open("v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=3389|Name=@FirewallAPI.dll,-28752|Desc=RemoteDesktop", 3389));
        // the real stored shape: resource-id name, service, no "RemoteDesktop" word
        assert!(fw_rule_open("v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=3389|App=%SystemRoot%\\system32\\svchost.exe|Svc=TermService|Name=@FirewallAPI.dll,-28752", 3389));
        assert!(!fw_rule_open("Action=Allow|Active=FALSE|Dir=In|Svc=TermService", 3389));
        assert!(!fw_rule_open("Action=Allow|Active=TRUE|Dir=Out|Svc=TermService", 3389));
        assert!(!fw_rule_open("Action=Block|Active=TRUE|Dir=In|Svc=TermService", 3389));
        assert!(!fw_rule_open("Action=Allow|Active=TRUE|Dir=In|Name=FileSharing", 3389));
        assert_eq!(fw_rule_enabled("v2.31|Action=Allow|Active=FALSE|Dir=In|Svc=TermService"), "v2.31|Action=Allow|Active=TRUE|Dir=In|Svc=TermService");
        assert_eq!(fw_rule_enabled("Action=Allow|Dir=In|Svc=TermService"), "Action=Allow|Dir=In|Svc=TermService|Active=TRUE");
        // a rule pinned to 3389 does not open a customised port; the service rule does
        assert!(!fw_rule_open("Action=Allow|Active=TRUE|Dir=In|LPort=3389", 3390));
        assert!(fw_rule_open("Action=Allow|Active=TRUE|Dir=In|LPort=3390", 3390));
        assert!(fw_rule_open("Action=Allow|Active=TRUE|Dir=In|Svc=TermService", 3390));
    }

    #[test]
    fn port_and_policy_read_as_windows_stores_them() {
        assert_eq!(port_of(None), 3389);
        assert_eq!(port_of(Some(3390)), 3390);
        assert_eq!(port_of(Some(0)), 3389);
        assert_eq!(port_of(Some(70000)), 3389);
        assert!(policy_denies(Some(1)));
        assert!(!policy_denies(Some(0)));
        assert!(!policy_denies(None));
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
        let bad = Preflight { home_edition: true, service_running: false, service_known: true, service_disabled: true, firewall_open: false, nla_on: false, policy_deny: true, port: 3390, user_allowed: Some(false) };
        let text = confirm_text(&bad);
        assert!(text.contains("Домашняя") && text.contains("TermService") && text.contains("брандмауэре") && text.contains("NLA"));
        let good = Preflight { home_edition: false, service_running: true, service_known: true, service_disabled: false, firewall_open: true, nla_on: true, policy_deny: false, port: 3389, user_allowed: Some(true) };
        let text = confirm_text(&good);
        assert!(!text.contains('•')); // nothing to warn about but the risk itself
        assert!(text.contains("паролем"));
        // written-but-blocked names every blocker, never reads as success
        let blocked = blocked_text(&bad);
        assert!(blocked.contains("家庭版") && blocked.contains("TermService") && blocked.contains("防火墙") && blocked.contains("NLA"), "{blocked}");
        assert!(blocked.contains("组策略") && blocked.contains("3390") && blocked.contains("远程桌面用户"), "{blocked}");
        // the status line: on-but-blocked is never plain "on"
        let status = status_text(true, &bad);
        assert!(status.contains("已写入，但还连不上"), "{status}");
        assert!(status_text(true, &good).contains("3389"));
        assert_eq!(blockers(&good).len(), 0);
        assert!(!status_text(false, &good).contains("3389"));
    }
}
