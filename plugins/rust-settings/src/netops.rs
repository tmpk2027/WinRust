//! Actions on a network adapter, shown under its details on the Network page: enable/disable, DHCP renew,
//! DNS cache flush, IP/DNS back to automatic, a public DNS, and the private/public network category.
//! Renew and the flush run as the signed-in user (documented IpHelper/DNS calls, no UAC); the rest need
//! administrator and go through one UAC prompt into this exe again (`--net ...`, see `apply.rs`), the same
//! shape as the Security page's `--sec` helper. Every action is verified by reading the adapter back;
//! a failure or a cancelled prompt is said in the bottom bar, never silently dropped.

use crate::{
    net, netdata,
    types::{Cmd, Row},
};

mod apply;
mod manual;
mod verify;
pub(crate) use apply::run_cli;
pub(crate) use manual::{Bad, Manual, ManualDraft};
pub(crate) use verify::Part;

/// The public DNS choices offered, (primary, secondary): AliDNS, 114DNS, Google.
pub(crate) const DNS: [(&str, &str); 3] = [("223.5.5.5", "223.6.6.6"), ("114.114.114.114", "114.114.115.115"), ("8.8.8.8", "8.8.4.4")];

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Op {
    Enable(bool), // true: enable the card, false: disable it
    Renew,        // ask DHCP for a fresh lease (IpRenewAddress)
    Flush,        // clear the DNS resolver cache
    IpAuto,       // IP address back to automatic (DHCP)
    Manual,       // IP address by hand (Action::manual; None while the prompt is still asking)
    DnsAuto,      // DNS servers back to automatic (DHCP)
    Dns(usize),   // DNS servers to DNS[i]
    Private(bool), // network category: true private, false public
}

/// One click on an adapter action row: what to do, and the card it was built for (name for netsh, GUID as
/// the stable id, index for the DHCP renew).
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Action {
    pub(crate) op: Op,
    pub(crate) name: String,
    pub(crate) guid: String,
    pub(crate) index: u32,
    pub(crate) manual: Option<Manual>, // Op::Manual only: the typed setup, validated before it gets here
}

impl Op {
    /// The `--net` helper code of this op (an allowlist: the elevated helper takes nothing else).
    fn code(self) -> &'static str {
        match self {
            Op::Enable(true) => "enable",
            Op::Enable(false) => "disable",
            Op::Renew => "renew",
            Op::Flush => "flush",
            Op::IpAuto => "ip-auto",
            Op::Manual => "ip-manual",
            Op::DnsAuto => "dns-auto",
            Op::Dns(0) => "dns0",
            Op::Dns(1) => "dns1",
            Op::Dns(_) => "dns2",
            Op::Private(true) => "private",
            Op::Private(false) => "public",
        }
    }

    fn from_code(code: &str) -> Option<Op> {
        Some(match code {
            "enable" => Op::Enable(true),
            "disable" => Op::Enable(false),
            "renew" => Op::Renew,
            "flush" => Op::Flush,
            "ip-auto" => Op::IpAuto,
            "ip-manual" => Op::Manual,
            "dns-auto" => Op::DnsAuto,
            "dns0" => Op::Dns(0),
            "dns1" => Op::Dns(1),
            "dns2" => Op::Dns(2),
            "private" => Op::Private(true),
            "public" => Op::Private(false),
            _ => return None,
        })
    }

    /// True when Windows wants administrator for this (one UAC prompt, unless already elevated).
    fn needs_admin(self) -> bool {
        !matches!(self, Op::Renew | Op::Flush)
    }
}

/// A "{8-4-4-4-12 hex}" adapter GUID and a connection name Windows itself would accept.
fn valid(guid: &str, name: &str) -> bool {
    let h: Vec<char> = guid.chars().collect();
    let guid_ok = h.len() == 38 && h[0] == '{' && h[37] == '}' && h.iter().enumerate().all(|(i, c)| matches!(i, 0 | 9 | 14 | 19 | 24 | 37) == (*c == '{' || *c == '}' || *c == '-') && (matches!(i, 0 | 9 | 14 | 19 | 24 | 37) || c.is_ascii_hexdigit()));
    guid_ok && !name.is_empty() && name.len() <= 128 && !name.chars().any(|c| c.is_control() || matches!(c, '"' | '\\' | '/' | ':' | '*' | '?' | '<' | '>' | '|'))
}

/// `rust-settings.exe --net <code> <guid> <index> <name>` as the elevated helper receives it.
pub(crate) fn parse_cli(args: &[String]) -> Option<Action> {
    let (code, guid, index, name, rest) = match args {
        [code, guid, index, name] => (code, guid, index, name, &[][..]),
        [code, guid, index, name, rest @ ..] => (code, guid, index, name, rest),
        _ => return None,
    };
    let op = Op::from_code(code)?;
    // the manual setup rides along as five more arguments, revalidated here: the elevated helper
    // trusts nothing the command line says beyond what manual::build accepts
    let manual = match (op, rest) {
        (Op::Manual, [ip, gateway, dns]) => {
            let none = |v: &String| if v == "-" { String::new() } else { v.clone() };
            Some(manual::build(ip, &none(gateway), &none(dns).replace(',', " ")).ok()?)
        }
        (Op::Manual, _) => return None,
        (_, []) => None,
        _ => return None,
    };
    let act = Action { op, name: name.clone(), guid: guid.clone(), index: index.parse().ok()?, manual };
    valid(&act.guid, &act.name).then_some(act)
}

pub(crate) fn encode_cli(act: &Action) -> Vec<String> {
    let mut out = vec!["--net".into(), act.op.code().into(), act.guid.clone(), act.index.to_string(), act.name.clone()];
    if let Some(m) = &act.manual {
        out.push(format!("{}/{}", m.ip, m.prefix));
        out.push(m.gateway.map(|g| g.to_string()).unwrap_or_else(|| "-".into()));
        out.push(if m.dns.is_empty() { "-".into() } else { m.dns.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(",") });
    }
    out
}

/// The manual-IP prompt, prefilled with what the adapter has now (its address, gateway and DNS),
/// so keeping the current numbers and changing one field is the easy path.
pub(crate) fn manual_draft(act: &Action) -> ManualDraft {
    let cur = fresh(act);
    let ip = cur.as_ref().and_then(|a| a.ipv4.iter().find(|(ip, _)| ip.octets()[..2] != [169, 254]).map(|(ip, p)| format!("{ip}/{p}"))).unwrap_or_default();
    let gateway = cur.as_ref().and_then(|a| a.gateway.iter().find(|g| g.parse::<std::net::Ipv4Addr>().is_ok()).cloned()).unwrap_or_default();
    let dns4: Vec<&String> = cur.as_ref().map(|a| a.dns.iter().filter(|d| d.parse::<std::net::Ipv4Addr>().is_ok()).collect()).unwrap_or_default();
    let dns = dns4.first().map(|d| (*d).clone()).unwrap_or_default();
    let dns2 = dns4.get(1).map(|d| (*d).clone()).unwrap_or_default();
    ManualDraft { step: 0, ip, gateway, dns, dns2 }
}

/// Validates one prompt field and builds the setup on the last one: Ok(Some) is ready to run.
pub(crate) fn manual_step(draft: &ManualDraft, text: &str) -> Result<Option<Manual>, Bad> {
    match draft.step {
        0 => manual::parse_ip(text).map(|_| None),
        1 => {
            let (ip, prefix) = manual::parse_ip(&draft.ip)?;
            manual::parse_gateway(text, ip, prefix).map(|_| None)
        }
        2 => manual::parse_dns_one(text).map(|_| None),
        _ => {
            // an alternate without a preferred would silently become the preferred: refuse it here
            if draft.dns.trim().is_empty() && !text.trim().is_empty() {
                return Err(Bad::Dns);
            }
            let dns = [draft.dns.trim(), text.trim()].into_iter().filter(|d| !d.is_empty()).collect::<Vec<_>>().join(", ");
            manual::build(&draft.ip, &draft.gateway, &dns).map(Some)
        }
    }
}

/// The IP assignment selector, right under the expanded adapter (where the read-only "IP assignment"
/// line used to be): two clickable rows, the current one marked. Automatic also returns DNS to
/// automatic, like Windows' own switch; manual opens the fill-in flow at once (address/prefix,
/// gateway, preferred and alternate DNS, prefilled with the current values).
pub(crate) fn ip_rows(a: &net::Adapter) -> Vec<Row> {
    let act = |op: Op| Cmd::Net(Action { op, name: a.name.clone(), guid: a.guid.clone(), index: a.index, manual: None });
    let current = |on: bool| if on { t!("текущий", "current", ja: "現在", pt: "atual", zh: "当前", es: "actual", de: "aktuell", fr: "actuel", tr: "geçerli", tw: "目前", uk: "поточний").into() } else { String::new() };
    vec![
        Row::Item(t!("Назначение IP: автоматически (DHCP), DNS тоже автоматически", "IP assignment: automatic (DHCP), DNS automatic too", ja: "IP の割り当て: 自動 (DHCP)、DNS も自動", pt: "Atribuição de IP: automática (DHCP), DNS também automático", zh: "IP 分配：自动 (DHCP)，DNS 一并自动", es: "Asignación de IP: automática (DHCP), DNS también automático", de: "IP-Zuweisung: automatisch (DHCP), DNS auch automatisch", fr: "Attribution IP : automatique (DHCP), DNS aussi automatique", tr: "IP ataması: otomatik (DHCP), DNS de otomatik", tw: "IP 指派：自動 (DHCP)，DNS 一併自動", uk: "Призначення IP: автоматично (DHCP), DNS теж автоматично").into(), current(a.dhcp), act(Op::IpAuto)),
        Row::Item(t!("Назначение IP: вручную — заполнить адрес, шлюз и DNS…", "IP assignment: manual — fill in address, gateway and DNS…", ja: "IP の割り当て: 手動 — アドレス、ゲートウェイ、DNS を入力…", pt: "Atribuição de IP: manual — preencher endereço, gateway e DNS…", zh: "IP 分配：手动——点此填写地址、网关和 DNS…", es: "Asignación de IP: manual — rellenar dirección, puerta de enlace y DNS…", de: "IP-Zuweisung: manuell — Adresse, Gateway und DNS ausfüllen…", fr: "Attribution IP : manuelle — saisir adresse, passerelle et DNS…", tr: "IP ataması: elle — adres, ağ geçidi ve DNS doldur…", tw: "IP 指派：手動——點此填寫位址、閘道和 DNS…", uk: "Призначення IP: вручну — заповнити адресу, шлюз і DNS…").into(), current(!a.dhcp), act(Op::Manual)),
    ]
}

/// The action rows under an expanded adapter, below its details and the IP selector.
pub(crate) fn rows(a: &net::Adapter) -> Vec<Row> {
    let act = |op: Op| Cmd::Net(Action { op, name: a.name.clone(), guid: a.guid.clone(), index: a.index, manual: None });
    let current = |on: bool| if on { t!("текущий", "current", ja: "現在", pt: "atual", zh: "当前", es: "actual", de: "aktuell", fr: "actuel", tr: "geçerli", tw: "目前", uk: "поточний").into() } else { String::new() };
    let mut out = vec![
        Row::Item(
            if a.disabled { t!("Включить этот адаптер", "Enable this adapter", ja: "このアダプターを有効にする", pt: "Ativar este adaptador", zh: "启用此网卡", es: "Habilitar este adaptador", de: "Diesen Adapter aktivieren", fr: "Activer cette carte", tr: "Bu bağdaştırıcıyı etkinleştir", tw: "啟用此網路介面卡", uk: "Увімкнути цей адаптер") } else { t!("Отключить этот адаптер", "Disable this adapter", ja: "このアダプターを無効にする", pt: "Desativar este adaptador", zh: "禁用此网卡", es: "Deshabilitar este adaptador", de: "Diesen Adapter deaktivieren", fr: "Désactiver cette carte", tr: "Bu bağdaştırıcıyı devre dışı bırak", tw: "停用此網路介面卡", uk: "Вимкнути цей адаптер") }.into(),
            if a.disabled { t!("отключён", "disabled", ja: "無効", pt: "desativado", zh: "已禁用", es: "deshabilitado", de: "deaktiviert", fr: "désactivée", tr: "devre dışı", tw: "已停用", uk: "вимкнено") } else { t!("включён", "enabled", ja: "有効", pt: "ativado", zh: "已启用", es: "habilitado", de: "aktiviert", fr: "activée", tr: "etkin", tw: "已啟用", uk: "увімкнено") }.into(),
            act(Op::Enable(a.disabled)),
        ),
        Row::Item(
            t!("Получить IP заново (DHCP)", "Get a new IP address (DHCP renew)", ja: "IP アドレスを再取得 (DHCP)", pt: "Obter um novo IP (renovar DHCP)", zh: "重新获取 IP（DHCP 续租）", es: "Obtener una IP nueva (renovar DHCP)", de: "Neue IP-Adresse holen (DHCP)", fr: "Obtenir une nouvelle IP (DHCP)", tr: "Yeni IP al (DHCP yenile)", tw: "重新取得 IP（DHCP 續租）", uk: "Отримати IP заново (DHCP)").into(),
            if a.dhcp { "DHCP".into() } else { t!("IP вручную", "manual IP", ja: "手動 IP", pt: "IP manual", zh: "手动 IP", es: "IP manual", de: "manuelle IP", fr: "IP manuelle", tr: "elle IP", tw: "手動 IP", uk: "IP вручну").into() },
            act(Op::Renew),
        ),
        Row::Item(t!("Сбросить кэш DNS", "Clear the DNS cache", ja: "DNS キャッシュを消去", pt: "Limpar o cache DNS", zh: "清除 DNS 缓存", es: "Borrar la caché DNS", de: "DNS-Cache leeren", fr: "Vider le cache DNS", tr: "DNS önbelleğini temizle", tw: "清除 DNS 快取", uk: "Очистити кеш DNS").into(), String::new(), act(Op::Flush)),
        Row::Item(t!("DNS: автоматически (DHCP)", "DNS: automatic (DHCP)", ja: "DNS: 自動 (DHCP)", pt: "DNS: automático (DHCP)", zh: "DNS 改为自动获取 (DHCP)", es: "DNS: automático (DHCP)", de: "DNS: automatisch (DHCP)", fr: "DNS : automatique (DHCP)", tr: "DNS: otomatik (DHCP)", tw: "DNS 改為自動取得 (DHCP)", uk: "DNS: автоматично (DHCP)").into(), current(!a.dns_static), act(Op::DnsAuto)),
    ];
    for (i, (primary, secondary)) in DNS.iter().enumerate() {
        let now = a.dns_static && a.dns.first().is_some_and(|d| d == primary);
        out.push(Row::Item(tf!("DNS: {}", "DNS: {}", ja: "DNS: {}", pt: "DNS: {}", zh: "DNS 改为 {}", es: "DNS: {}", de: "DNS: {}", fr: "DNS : {}", tr: "DNS: {}", tw: "DNS 改為 {}", uk: "DNS: {}", primary), if now { current(true) } else { format!("+ {secondary}") }, act(Op::Dns(i))));
    }
    if let Some(private) = a.private {
        out.push(Row::Item(
            if private { t!("Сеть: сделать публичной", "Network: make it public", ja: "ネットワーク: パブリックにする", pt: "Rede: tornar pública", zh: "网络类型改为公用", es: "Red: hacerla pública", de: "Netzwerk: öffentlich machen", fr: "Réseau : le rendre public", tr: "Ağ: genel yap", tw: "網路類型改為公用", uk: "Мережа: зробити публічною") } else { t!("Сеть: сделать частной", "Network: make it private", ja: "ネットワーク: プライベートにする", pt: "Rede: tornar privada", zh: "网络类型改为专用", es: "Red: hacerla privada", de: "Netzwerk: privat machen", fr: "Réseau : le rendre privé", tr: "Ağ: özel yap", tw: "網路類型改為私人", uk: "Мережа: зробити приватною") }.into(),
            if private { t!("частная", "private", ja: "プライベート", pt: "privada", zh: "专用", es: "privada", de: "privat", fr: "privé", tr: "özel", tw: "私人", uk: "приватна") } else { t!("публичная", "public", ja: "パブリック", pt: "pública", zh: "公用", es: "pública", de: "öffentlich", fr: "public", tr: "genel", tw: "公用", uk: "публічна") }.into(),
            act(Op::Private(!private)),
        ));
    }
    out
}

/// A click on an action row: says what it is doing, does it in a thread (a DHCP renew or a UAC prompt can
/// take a while), then says the real result and reads the Network page again.
pub(crate) fn run(act: Action, note: fn(String)) {
    note(match act.op {
        Op::Renew => t!("Получение IP-адреса…", "Getting an IP address…", ja: "IP アドレスを取得しています…", pt: "Obtendo um endereço IP…", zh: "正在重新获取 IP…", es: "Obteniendo una dirección IP…", de: "IP-Adresse wird geholt …", fr: "Obtention d’une adresse IP…", tr: "IP adresi alınıyor…", tw: "正在重新取得 IP…", uk: "Отримання IP-адреси…").into(),
        _ => t!("Выполняется…", "Working…", ja: "実行しています…", pt: "Executando…", zh: "正在执行…", es: "Ejecutando…", de: "Wird ausgeführt …", fr: "En cours…", tr: "Çalışıyor…", tw: "正在執行…", uk: "Виконується…").into(),
    });
    std::thread::spawn(move || {
        let msg = execute(&act);
        netdata::read(); // the list shows the new state (net_arrived rebuilds the page)
        note(msg);
    });
}

/// What the manual-IP prompt says when a field is refused.
pub(crate) fn manual_bad_text(bad: Bad) -> &'static str {
    match bad {
        Bad::Ip => t!("Не IP/префикс: пишите как 192.168.1.10/24", "Not an IP/prefix: write it like 192.168.1.10/24", zh: "IP 格式不对：照 192.168.1.10/24 这样填", tw: "IP 格式不對：照 192.168.1.10/24 這樣填", uk: "Не IP/префікс: пишіть як 192.168.1.10/24"),
        Bad::Gateway => t!("Шлюз должен быть в той же подсети, что и IP, или пустым", "Gateway must be in the same subnet as the IP, or empty", zh: "网关不对：要和 IP 同一网段，或留空", tw: "閘道不對：要和 IP 同一網段，或留空", uk: "Шлюз має бути в тій самій підмережі, що й IP, або порожній"),
        Bad::Dns => t!("DNS: один адрес, или пусто (автоматически / нет)", "DNS: one address, or empty (automatic / none)", zh: "DNS 不对：填一个地址，或留空（自动/不设）", tw: "DNS 不對：填一個位址，或留空（自動/不設）", uk: "DNS: одна адреса, або порожньо (автоматично / немає)"),
    }
}

/// The adapter as it is right now, by GUID.
fn fresh(act: &Action) -> Option<net::Adapter> {
    net::adapters().into_iter().find(|a| a.guid.eq_ignore_ascii_case(&act.guid))
}

/// The checks that make an action pointless, said plainly instead of a bare Windows error: pure, unit-tested.
fn pointless(op: Op, cur: &net::Adapter) -> Option<&'static str> {
    match op {
        Op::Renew if cur.disabled => Some(t!("Адаптер отключён: сначала включите его", "The adapter is disabled: enable it first", ja: "アダプターが無効です。先に有効にしてください", pt: "O adaptador está desativado: ative-o primeiro", zh: "网卡已禁用，请先启用它", es: "El adaptador está deshabilitado: actívalo primero", de: "Der Adapter ist deaktiviert: erst aktivieren", fr: "La carte est désactivée : activez-la d’abord", tr: "Bağdaştırıcı devre dışı: önce etkinleştirin", tw: "網路介面卡已停用，請先啟用它", uk: "Адаптер вимкнено: спочатку увімкніть його")),
        Op::Renew if !cur.dhcp => Some(t!("IP задан вручную: сначала верните автоматический IP", "The IP is set by hand: switch it back to automatic first", ja: "IP が手動設定です。先に自動に戻してください", pt: "O IP é manual: volte ao automático primeiro", zh: "当前是手动 IP，请先改回自动获取", es: "La IP es manual: vuelve a la automática primero", de: "Die IP ist manuell: erst auf automatisch zurück", fr: "L’IP est manuelle : repassez-la en automatique d’abord", tr: "IP elle ayarlı: önce otomatiğe dönün", tw: "目前是手動 IP，請先改回自動取得", uk: "IP задано вручну: спочатку поверніть автоматичний")),
        Op::Private(_) if cur.private.is_none() => Some(t!("Тип этой сети изменить нельзя (домен или нет подключения)", "This network's type cannot be changed (domain, or not connected)", ja: "このネットワークの種類は変更できません（ドメイン、または未接続）", pt: "O tipo desta rede não pode mudar (domínio ou sem conexão)", zh: "这个网络的类型改不了（域网络或未连接）", es: "El tipo de esta red no se puede cambiar (dominio o sin conexión)", de: "Der Typ dieses Netzwerks ist nicht änderbar (Domäne oder nicht verbunden)", fr: "Le type de ce réseau ne peut pas changer (domaine ou non connecté)", tr: "Bu ağın türü değiştirilemez (etki alanı veya bağlı değil)", tw: "這個網路的類型改不了（網域網路或未連線）", uk: "Тип цієї мережі змінити не можна (домен або немає підключення)")),
        _ => None,
    }
}

fn execute(act: &Action) -> String {
    let Some(cur) = fresh(act) else {
        return tf!("Адаптер «{}» больше не найден, список обновлён", "Adapter \"{}\" is gone; the list was refreshed", ja: "アダプター「{}」が見つかりません。一覧を更新しました", pt: "O adaptador \"{}\" sumiu; a lista foi atualizada", zh: "网卡“{}”已不存在，列表已刷新", es: "El adaptador «{}» ya no existe; la lista se actualizó", de: "Adapter „{}“ ist weg; die Liste wurde aktualisiert", fr: "La carte « {} » a disparu ; la liste a été actualisée", tr: "\"{}\" bağdaştırıcısı yok; liste yenilendi", tw: "網路介面卡「{}」已不存在，清單已重新整理", uk: "Адаптер «{}» зник; список оновлено", act.name);
    };
    if let Some(m) = pointless(act.op, &cur) {
        return m.into();
    }
    // every outcome keeps its reason: a cancelled prompt, a helper that never started, a wait that
    // timed out, and the parts that read back different are four different messages
    let done: apply::Elev = if !act.op.needs_admin() {
        match act.op {
            Op::Flush => if apply::flush_dns() { apply::Elev::Done } else { apply::Elev::Failed(vec![Part::Action], vec![]) },
            _ => match apply::renew(cur.index) {
                0 => apply::Elev::Done,
                5 => apply::elevated(act), // ERROR_ACCESS_DENIED: this Windows wants admin even for a renew
                _ => apply::Elev::Failed(vec![Part::Action], vec![]),
            },
        }
    } else if apply::is_admin() {
        match apply::apply(act) {
            Ok(()) => apply::Elev::Done,
            Err((bad, applied)) => apply::Elev::Failed(bad, applied),
        }
    } else {
        apply::elevated(act)
    };
    match done {
        apply::Elev::Done => done_text(act),
        apply::Elev::Cancelled => t!("Отменено: запрос прав администратора отклонён", "Cancelled: the administrator prompt was declined", ja: "キャンセルされました: 管理者プロンプトが拒否されました", pt: "Cancelado: o prompt de administrador foi recusado", zh: "已取消：你拒绝了管理员权限请求", es: "Cancelado: se rechazó el aviso de administrador", de: "Abgebrochen: Die Administratorabfrage wurde abgelehnt", fr: "Annulé : la demande d’administrateur a été refusée", tr: "İptal edildi: yönetici istemi reddedildi", tw: "已取消：你拒絕了系統管理員權限請求", uk: "Скасовано: запит прав адміністратора відхилено").into(),
        apply::Elev::LaunchFailed(code) => tf!("Не удалось запустить помощника с правами администратора (ошибка {code})", "Could not start the administrator helper (error {code})", ja: "管理者ヘルパーを起動できませんでした (エラー {code})", pt: "Não foi possível iniciar o auxiliar de administrador (erro {code})", zh: "管理员助手没能启动（错误 {code}），不是你取消的", es: "No se pudo iniciar el auxiliar de administrador (error {code})", de: "Der Administrator-Helfer konnte nicht starten (Fehler {code})", fr: "Impossible de démarrer l’assistant administrateur (erreur {code})", tr: "Yönetici yardımcısı başlatılamadı (hata {code})", tw: "系統管理員助手沒能啟動（錯誤 {code}），不是你取消的", uk: "Не вдалося запустити помічника з правами адміністратора (помилка {code})"),
        apply::Elev::TimedOut => t!("Ожидание истекло: действие может ещё выполняться в фоне, обновите список позже", "Timed out waiting: the action may still be running in the background, refresh the list later", ja: "待機がタイムアウトしました: 操作はまだバックグラウンドで実行中の可能性があります。後で一覧を更新してください", pt: "Tempo de espera esgotado: a ação pode ainda estar em execução em segundo plano, atualize a lista depois", zh: "等待超时：操作可能还在后台进行，请稍后刷新列表查看", es: "Tiempo de espera agotado: la acción puede seguir en segundo plano, actualiza la lista después", de: "Zeitüberschreitung: Die Aktion läuft möglicherweise noch im Hintergrund, Liste später aktualisieren", fr: "Délai dépassé : l’action peut encore tourner en arrière-plan, actualisez la liste plus tard", tr: "Bekleme zaman aşımına uğradı: işlem arka planda hâlâ çalışıyor olabilir, listeyi sonra yenileyin", tw: "等待逾時：操作可能還在背景進行，請稍後重新整理清單查看", uk: "Очікування вичерпано: дія може ще виконуватися у фоні, оновіть список пізніше").into(),
        apply::Elev::Failed(bad, applied) => verify::failed_text(&act.name, &bad, &applied),
    }
}

/// What a verified action says in the bottom bar.
fn done_text(act: &Action) -> String {
    let name = &act.name;
    match act.op {
        Op::Enable(true) => tf!("Адаптер «{}» включён", "Adapter \"{}\" is enabled", ja: "アダプター「{}」を有効にしました", pt: "Adaptador \"{}\" ativado", zh: "网卡“{}”已启用", es: "Adaptador «{}» habilitado", de: "Adapter „{}“ ist aktiviert", fr: "Carte « {} » activée", tr: "\"{}\" bağdaştırıcısı etkinleştirildi", tw: "網路介面卡「{}」已啟用", uk: "Адаптер «{}» увімкнено", name),
        Op::Enable(false) => tf!("Адаптер «{}» отключён", "Adapter \"{}\" is disabled", ja: "アダプター「{}」を無効にしました", pt: "Adaptador \"{}\" desativado", zh: "网卡“{}”已禁用", es: "Adaptador «{}» deshabilitado", de: "Adapter „{}“ ist deaktiviert", fr: "Carte « {} » désactivée", tr: "\"{}\" bağdaştırıcısı devre dışı bırakıldı", tw: "網路介面卡「{}」已停用", uk: "Адаптер «{}» вимкнено", name),
        Op::Renew => match fresh(act).and_then(|a| a.ipv4.into_iter().find(|(ip, _)| ip.octets()[..2] != [169, 254])) {
            Some((ip, _)) => tf!("Новый IP-адрес: {}", "New IP address: {}", ja: "新しい IP アドレス: {}", pt: "Novo endereço IP: {}", zh: "已重新获取 IP：{}", es: "Nueva dirección IP: {}", de: "Neue IP-Adresse: {}", fr: "Nouvelle adresse IP : {}", tr: "Yeni IP adresi: {}", tw: "已重新取得 IP：{}", uk: "Нова IP-адреса: {}", ip),
            None => tf!("IP обновлён, но адрес не получен (DHCP не ответил)", "The lease was renewed but no address came (DHCP did not answer)", ja: "リースは更新されましたがアドレスがありません（DHCP が応答しません）", pt: "A concessão foi renovada, mas sem endereço (o DHCP não respondeu)", zh: "已续租，但没拿到地址（DHCP 没响应）", es: "La concesión se renovó, pero sin dirección (DHCP no respondió)", de: "Lease erneuert, aber keine Adresse (DHCP antwortete nicht)", fr: "Bail renouvelé, mais aucune adresse (DHCP sans réponse)", tr: "Kira yenilendi ama adres yok (DHCP yanıt vermedi)", tw: "已續租，但沒拿到位址（DHCP 沒回應）", uk: "Оренду оновлено, але адреси немає (DHCP не відповів)"),
        },
        Op::Flush => t!("Кэш DNS сброшен", "DNS cache cleared", ja: "DNS キャッシュを消去しました", pt: "Cache DNS limpo", zh: "DNS 缓存已清除", es: "Caché DNS borrada", de: "DNS-Cache geleert", fr: "Cache DNS vidé", tr: "DNS önbelleği temizlendi", tw: "DNS 快取已清除", uk: "Кеш DNS очищено").into(),
        Op::IpAuto => tf!("«{}»: IP-адрес снова автоматический (DHCP)", "\"{}\": IP and DNS are automatic again (DHCP)", ja: "「{}」: IP アドレスが自動に戻りました (DHCP)", pt: "\"{}\": o IP voltou a ser automático (DHCP)", zh: "“{}”已改回自动获取 IP (DHCP)，DNS 一并自动", es: "«{}»: la IP vuelve a ser automática (DHCP)", de: "„{}“: Die IP-Adresse ist wieder automatisch (DHCP)", fr: "« {} » : l’adresse IP est de nouveau automatique (DHCP)", tr: "\"{}\": IP adresi yeniden otomatik (DHCP)", tw: "「{}」已改回自動取得 IP (DHCP)，DNS 一併自動", uk: "«{}»: IP-адреса знову автоматична (DHCP)", name),
        Op::Manual => tf!("«{}»: IP-адрес задан вручную: {}", "\"{}\": the IP address is manual now: {}", ja: "「{}」: IP アドレスを手動にしました: {}", pt: "\"{}\": o IP agora é manual: {}", zh: "“{}”已手动设置 IP：{}", es: "«{}»: la IP ahora es manual: {}", de: "„{}“: Die IP-Adresse ist jetzt manuell: {}", fr: "« {} » : l’adresse IP est maintenant manuelle : {}", tr: "\"{}\": IP adresi artık elle ayarlı: {}", tw: "「{}」已手動設定 IP：{}", uk: "«{}»: IP-адресу задано вручну: {}", name, act.manual.as_ref().map(|m| format!("{}/{}", m.ip, m.prefix)).unwrap_or_default()),
        Op::DnsAuto => tf!("«{}»: DNS снова автоматический (DHCP)", "\"{}\": DNS is automatic again (DHCP)", ja: "「{}」: DNS が自動に戻りました (DHCP)", pt: "\"{}\": o DNS voltou a ser automático (DHCP)", zh: "“{}”的 DNS 已改回自动获取 (DHCP)", es: "«{}»: el DNS vuelve a ser automático (DHCP)", de: "„{}“: DNS ist wieder automatisch (DHCP)", fr: "« {} » : le DNS est de nouveau automatique (DHCP)", tr: "\"{}\": DNS yeniden otomatik (DHCP)", tw: "「{}」的 DNS 已改回自動取得 (DHCP)", uk: "«{}»: DNS знову автоматичний (DHCP)", name),
        Op::Dns(i) => tf!("«{}»: DNS теперь {}", "\"{}\": DNS is now {}", ja: "「{}」: DNS は {} になりました", pt: "\"{}\": o DNS agora é {}", zh: "“{}”的 DNS 已改为 {}", es: "«{}»: el DNS ahora es {}", de: "„{}“: DNS ist jetzt {}", fr: "« {} » : le DNS est maintenant {}", tr: "\"{}\": DNS artık {}", tw: "「{}」的 DNS 已改為 {}", uk: "«{}»: DNS тепер {}", name, DNS[i].0),
        Op::Private(true) => tf!("«{}»: сеть теперь частная", "\"{}\": the network is now private", ja: "「{}」: ネットワークがプライベートになりました", pt: "\"{}\": a rede agora é privada", zh: "“{}”已改为专用网络", es: "«{}»: la red ahora es privada", de: "„{}“: Das Netzwerk ist jetzt privat", fr: "« {} » : le réseau est maintenant privé", tr: "\"{}\": ağ artık özel", tw: "「{}」已改為私人網路", uk: "«{}»: мережа тепер приватна", name),
        Op::Private(false) => tf!("«{}»: сеть теперь публичная", "\"{}\": the network is now public", ja: "「{}」: ネットワークがパブリックになりました", pt: "\"{}\": a rede agora é pública", zh: "“{}”已改为公用网络", es: "«{}»: la red ahora es pública", de: "„{}“: Das Netzwerk ist jetzt öffentlich", fr: "« {} » : le réseau est maintenant public", tr: "\"{}\": ağ artık genel", tw: "「{}」已改為公用網路", uk: "«{}»: мережа тепер публічна", name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(op: Op) -> Action {
        Action { op, name: "Wi-Fi 2".into(), guid: "{12345678-9ABC-DEF0-1234-56789ABCDEF0}".into(), index: 7, manual: None }
    }

    #[test]
    fn net_ops_round_trip_through_cli_args() {
        for op in [Op::Enable(true), Op::Enable(false), Op::Renew, Op::Flush, Op::IpAuto, Op::DnsAuto, Op::Dns(0), Op::Dns(1), Op::Dns(2), Op::Private(true), Op::Private(false)] {
            let encoded = encode_cli(&act(op));
            assert_eq!(encoded[0], "--net");
            assert_eq!(parse_cli(&encoded[1..]), Some(act(op)));
            assert_eq!(op.needs_admin(), !matches!(op, Op::Renew | Op::Flush));
        }
    }

    #[test]
    fn manual_ip_round_trips_and_revalidates() {
        let mut a = act(Op::Manual);
        a.manual = Some(manual::build("192.168.1.10/24", "192.168.1.1", "223.5.5.5, 223.6.6.6").unwrap());
        assert_eq!(parse_cli(&encode_cli(&a)[1..]), Some(a.clone()));
        a.manual = Some(manual::build("10.0.0.5/24", "", "").unwrap());
        assert_eq!(parse_cli(&encode_cli(&a)[1..]), Some(a));
        // a hand-edited command line with a gateway outside the subnet is refused, not applied
        let s = |xs: &[&str]| xs.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(parse_cli(&s(&["ip-manual", "{12345678-9ABC-DEF0-1234-56789ABCDEF0}", "7", "Ethernet", "192.168.1.10/24", "10.0.0.1", "-"])), None);
        assert_eq!(parse_cli(&s(&["ip-manual", "{12345678-9ABC-DEF0-1234-56789ABCDEF0}", "7", "Ethernet"])), None);
        assert!(done_text(&act(Op::Manual)).contains("Wi-Fi 2"));
    }

    #[test]
    fn parse_cli_accepts_only_allowlisted_ops_and_real_guids() {
        let s = |xs: &[&str]| xs.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(parse_cli(&s(&["dns0", "{12345678-9ABC-DEF0-1234-56789ABCDEF0}", "7", "Ethernet"])).is_some());
        assert_eq!(parse_cli(&s(&["format", "{12345678-9ABC-DEF0-1234-56789ABCDEF0}", "7", "Ethernet"])), None);
        assert_eq!(parse_cli(&s(&["dns9", "{12345678-9ABC-DEF0-1234-56789ABCDEF0}", "7", "Ethernet"])), None);
        assert_eq!(parse_cli(&s(&["enable", "not-a-guid", "7", "Ethernet"])), None);
        assert_eq!(parse_cli(&s(&["enable", "{12345678-9ABC-DEF0-1234-56789ABCDEF0}", "x", "Ethernet"])), None);
        assert_eq!(parse_cli(&s(&["enable", "{12345678-9ABC-DEF0-1234-56789ABCDEF0}", "7", "bad\"name"])), None);
        assert_eq!(parse_cli(&s(&["enable", "{12345678-9ABC-DEF0-1234-56789ABCDEF0}", "7"])), None);
    }

    fn adapter(disabled: bool, dhcp: bool, private: Option<bool>) -> net::Adapter {
        net::Adapter {
            name: "Wi-Fi 2".into(),
            guid: "{12345678-9ABC-DEF0-1234-56789ABCDEF0}".into(),
            index: 7,
            disabled,
            private,
            dns_static: true,
            desc: String::new(),
            wifi: true,
            up: !disabled,
            speed: 0,
            ipv4: vec![],
            ipv6: vec![],
            gateway: vec![],
            dns: vec!["223.5.5.5".into()],
            mac: String::new(),
            traffic: (0, 0),
            dhcp,
            internet: None,
        }
    }

    fn ops(rows: &[Row]) -> Vec<Op> {
        rows.iter()
            .map(|r| match r {
                Row::Item(_, _, Cmd::Net(act)) => act.op,
                _ => panic!("every adapter action row is a clickable Net item"),
            })
            .collect()
    }

    #[test]
    fn expanded_adapter_offers_every_action_in_order() {
        let got = rows(&adapter(false, true, Some(true)));
        assert_eq!(ops(&got), vec![Op::Enable(false), Op::Renew, Op::Flush, Op::DnsAuto, Op::Dns(0), Op::Dns(1), Op::Dns(2), Op::Private(false)]);
        // a disabled card offers enabling, and no category row while no network is attached to it
        let got = rows(&adapter(true, true, None));
        assert_eq!(ops(&got), vec![Op::Enable(true), Op::Renew, Op::Flush, Op::DnsAuto, Op::Dns(0), Op::Dns(1), Op::Dns(2)]);
        // a public network offers making it private
        assert_eq!(ops(&rows(&adapter(false, false, Some(false)))).last(), Some(&Op::Private(true)));
    }

    #[test]
    fn ip_assignment_is_a_clickable_selector_with_the_current_one_marked() {
        let auto = ip_rows(&adapter(false, true, Some(true)));
        assert_eq!(ops(&auto), vec![Op::IpAuto, Op::Manual]);
        let marks: Vec<&str> = auto.iter().map(|r| match r { Row::Item(_, v, _) => v.as_str(), _ => panic!("selector rows are items") }).collect();
        assert!(!marks[0].is_empty() && marks[1].is_empty(), "DHCP card: automatic is current");
        let manual = ip_rows(&adapter(false, false, Some(true)));
        let marks: Vec<&str> = manual.iter().map(|r| match r { Row::Item(_, v, _) => v.as_str(), _ => panic!("selector rows are items") }).collect();
        assert!(marks[0].is_empty() && !marks[1].is_empty(), "manual card: manual is current");
    }

    #[test]
    fn manual_prompt_validates_each_field_and_builds_on_the_last() {
        let mut draft = ManualDraft { step: 0, ip: String::new(), gateway: String::new(), dns: String::new(), dns2: String::new() };
        assert_eq!(manual_step(&draft, "192.168.1.10/24"), Ok(None));
        assert_eq!(manual_step(&draft, "192.168.1.0/24"), Err(Bad::Ip));
        draft.ip = "192.168.1.10/24".into();
        draft.step = 1;
        assert_eq!(manual_step(&draft, "192.168.2.1"), Err(Bad::Gateway));
        assert_eq!(manual_step(&draft, "192.168.1.1"), Ok(None));
        draft.gateway = "192.168.1.1".into();
        draft.step = 2;
        assert_eq!(manual_step(&draft, "223.5.5.5, 223.6.6.6"), Err(Bad::Dns), "preferred is one address");
        assert_eq!(manual_step(&draft, "223.5.5.5"), Ok(None));
        draft.dns = "223.5.5.5".into();
        draft.step = 3;
        let built = manual_step(&draft, "223.6.6.6").unwrap().unwrap();
        assert_eq!(built.dns.len(), 2);
        assert_eq!(manual_step(&draft, "223.5.5.5"), Err(Bad::Dns), "no duplicates");
        draft.dns = String::new();
        assert_eq!(manual_step(&draft, "223.6.6.6"), Err(Bad::Dns), "alternate without preferred");
        assert!(manual_step(&draft, "").unwrap().is_some(), "both empty: DNS automatic");
    }

    #[test]
    fn pointless_actions_are_refused_with_a_reason() {
        assert!(pointless(Op::Renew, &adapter(true, true, None)).is_some(), "renew on a disabled card");
        assert!(pointless(Op::Renew, &adapter(false, false, None)).is_some(), "renew with a manual IP");
        assert!(pointless(Op::Renew, &adapter(false, true, None)).is_none(), "renew on a DHCP card goes ahead");
        assert!(pointless(Op::Private(true), &adapter(false, true, None)).is_some(), "category of a domain/unconnected network");
        assert!(pointless(Op::Private(true), &adapter(false, true, Some(false))).is_none());
        for op in [Op::Enable(true), Op::Enable(false), Op::Flush, Op::IpAuto, Op::DnsAuto, Op::Dns(0)] {
            assert!(pointless(op, &adapter(true, false, None)).is_none(), "{op:?} is never pointless");
        }
    }

    #[test]
    fn guid_and_name_validation_rejects_injection_shapes() {
        assert!(valid("{12345678-9ABC-DEF0-1234-56789ABCDEF0}", "Wi-Fi 2"));
        assert!(!valid("12345678-9ABC-DEF0-1234-56789ABCDEF0", "Wi-Fi 2"), "braces are part of the id");
        assert!(!valid("{12345678-9ABC-DEF0-1234-56789ABCDEF}", "Wi-Fi 2"), "short GUID");
        assert!(!valid("{12345678-9ABC-DEF0-1234-56789ABCDEFZ}", "Wi-Fi 2"), "non-hex GUID");
        assert!(!valid("{12345678-9ABC-DEF0-1234-56789ABCDEF0}", ""));
        assert!(!valid("{12345678-9ABC-DEF0-1234-56789ABCDEF0}", "x\" & calc"));
        assert!(!valid("{12345678-9ABC-DEF0-1234-56789ABCDEF0}", "a/b"));
    }

    #[test]
    fn done_text_names_the_card_and_the_new_dns() {
        assert!(done_text(&act(Op::Enable(true))).contains("Wi-Fi 2"));
        assert!(done_text(&act(Op::Enable(false))).contains("Wi-Fi 2"));
        assert!(done_text(&act(Op::Dns(0))).contains("223.5.5.5"));
        assert!(done_text(&act(Op::Dns(1))).contains("114.114.114.114"));
        assert!(done_text(&act(Op::Dns(2))).contains("8.8.8.8"));
        assert!(done_text(&act(Op::IpAuto)).contains("DHCP"));
        assert!(done_text(&act(Op::DnsAuto)).contains("DHCP"));
        assert_ne!(done_text(&act(Op::Private(true))), done_text(&act(Op::Private(false))));
        assert!(!done_text(&act(Op::Flush)).is_empty());
    }
}
