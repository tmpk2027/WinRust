//! Connections page rows: one row per TCP/UDP connection with its owning
//! process, plus that process's whole download/upload speed (ETW counts per
//! process, not per connection, so the columns say "App").
use crate::data::*;
use std::collections::HashMap;
use super::{Row, build::BuildCtx, fmt_net_ru, rows::sort_rows};

fn state_name(state: u32) -> &'static str {
    // MIB_TCP_STATE
    match state {
        1 => t!("Закрыто", "Closed", ja: "閉じています", pt: "Fechado", zh: "已关闭", es: "Cerrado", de: "Geschlossen", fr: "Fermé", tr: "Kapalı", tw: "已關閉", uk: "Закрито"),
        2 => "LISTEN",
        3 => "SYN-SENT",
        4 => "SYN-RECEIVED",
        5 => t!("Установлено", "Established", ja: "確立済み", pt: "Estabelecido", zh: "已建立", es: "Establecido", de: "Hergestellt", fr: "Établie", tr: "Kuruldu", tw: "已建立", uk: "Встановлено"),
        6 => "FIN-WAIT-1",
        7 => "FIN-WAIT-2",
        8 => "CLOSE-WAIT",
        9 => "CLOSING",
        10 => "LAST-ACK",
        11 => "TIME-WAIT",
        12 => "DELETE-TCB",
        _ => "—",
    }
}

pub(super) fn conn_rows(d: &Data, c: &BuildCtx, q: &str) -> Vec<Row> {
    let names: HashMap<u32, &Proc> = d.procs.iter().map(|p| (p.pid, p)).collect();
    let etw = d.etw.is_some();
    let mut rows: Vec<Row> = d
        .conn.list
        .iter()
        .map(|cn| {
            let proc = names.get(&cn.pid);
            let name = proc.map_or_else(|| format!("PID {}", cn.pid), |p| p.name.clone());
            let (rx, tx) = d.net.get(&cn.pid).copied().unwrap_or((0.0, 0.0));
            let proto = if cn.tcp { "TCP" } else { "UDP" };
            let state = if cn.tcp { state_name(cn.state) } else { "—" };
            Row {
                key: format!("conn:{}:{}:{}:{}", cn.pid, proto, cn.local, cn.remote),
                icon_path: proc.and_then(|p| p.exe.clone()),
                cells: vec![
                    name,
                    cn.pid.to_string(),
                    proto.into(),
                    cn.local.clone(),
                    if cn.remote.is_empty() { "—".into() } else { cn.remote.clone() },
                    state.into(),
                    fmt_net_ru(rx, etw),
                    fmt_net_ru(tx, etw),
                ],
                sortv: vec![f64::NAN, cn.pid as f64, f64::NAN, f64::NAN, f64::NAN, f64::NAN, rx, tx],
                heat: vec![None; 8],
                pids: vec![cn.pid],
                ..Default::default()
            }
        })
        .filter(|r| q.is_empty() || r.cells.iter().any(|cell| cell.to_lowercase().contains(q)))
        .collect();
    sort_rows(&mut rows, &c.sort, |r| r);
    // Honest headings instead of a silently empty or speed-less list.
    let mut head: Vec<Row> = vec![];
    let note = |text: String| Row { key: format!("\0conn-note-{text}"), header: true, cells: vec![text], ..Default::default() };
    if !d.conn.ok {
        head.push(note(t!("Не удалось прочитать таблицу подключений Windows — список может быть неполным", "The Windows connection table could not be read - the list may be incomplete", ja: "Windows の接続テーブルを読み取れませんでした。一覧が不完全な場合があります", pt: "Não foi possível ler a tabela de conexões do Windows - a lista pode estar incompleta", zh: "无法读取 Windows 连接表——列表可能不完整", es: "No se pudo leer la tabla de conexiones de Windows; la lista puede estar incompleta", de: "Die Windows-Verbindungstabelle konnte nicht gelesen werden - die Liste kann unvollständig sein", fr: "Impossible de lire la table des connexions Windows - la liste peut être incomplète", tr: "Windows bağlantı tablosu okunamadı - liste eksik olabilir", tw: "無法讀取 Windows 連線表——清單可能不完整", uk: "Не вдалося прочитати таблицю підключень Windows — список може бути неповним").into()));
    } else if rows.is_empty() && q.is_empty() {
        head.push(note(t!("Подключений нет", "No connections", ja: "接続はありません", pt: "Sem conexões", zh: "没有连接", es: "Sin conexiones", de: "Keine Verbindungen", fr: "Aucune connexion", tr: "Bağlantı yok", tw: "沒有連線", uk: "Підключень немає").into()));
    }
    if !etw {
        head.push(note(t!("Скорость по приложениям (↓/↑) требует прав администратора: без них Windows не отдаёт счётчики по процессам. Сами подключения видны и без них", "Per-app download/upload speed needs administrator rights: without them Windows does not give per-process counters. The connections themselves are visible either way", ja: "アプリごとのダウンロード/アップロード速度には管理者権限が必要です。権限がないと Windows はプロセスごとのカウンターを渡しません。接続自体はどちらでも表示されます", pt: "A velocidade de download/upload por aplicativo exige direitos de administrador: sem eles o Windows não fornece contadores por processo. As conexões em si são visíveis de qualquer forma", zh: "每应用下载/上传速度需要管理员权限：没有权限时 Windows 不提供按进程的计数。连接本身无论如何都能看到", es: "La velocidad de descarga/subida por aplicación necesita permisos de administrador: sin ellos Windows no da contadores por proceso. Las conexiones se ven en cualquier caso", de: "Download-/Upload-Geschwindigkeit pro App braucht Administratorrechte: ohne sie gibt Windows keine Zähler pro Prozess heraus. Die Verbindungen selbst sind so oder so sichtbar", fr: "La vitesse de téléchargement/envoi par application exige les droits d'administrateur : sans eux, Windows ne donne pas les compteurs par processus. Les connexions elles-mêmes restent visibles", tr: "Uygulama başına indirme/yükleme hızı yönetici izni gerektirir: izin olmadan Windows işlem başına sayaç vermez. Bağlantıların kendisi her durumda görünür", tw: "每應用程式下載/上傳速度需要系統管理員權限：沒有權限時 Windows 不提供依處理程序的計數。連線本身無論如何都能看到", uk: "Швидкість завантаження/віддачі по програмах потребує прав адміністратора: без них Windows не віддає лічильники по процесах. Самі підключення видно в будь-якому разі").into()));
    }
    head.extend(rows);
    head
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{data::conn::Conn, model::Page, store};
    use std::collections::HashSet;

    #[test]
    fn connection_rows_name_the_process_and_say_when_speeds_need_admin() {
        let mut d = Data::new(store::Settings::default());
        d.etw = None;
        d.conn.list = vec![
            Conn { pid: 42, tcp: true, local: "192.168.1.5:5000".into(), remote: "93.184.216.34:443".into(), state: 5 },
            Conn { pid: 7, tcp: false, local: "0.0.0.0:53".into(), remote: String::new(), state: 0 },
        ];
        let expanded = HashSet::new();
        let ctx = BuildCtx { page: Page::Connections, search: "", expanded: &expanded, sort: vec![(6, true)] };
        let rows = conn_rows(&d, &ctx, "");
        assert!(rows[0].header && rows[0].cells[0].contains("администратора"), "{}", rows[0].cells[0]);
        let tcp = rows.iter().find(|r| r.cells.get(2).is_some_and(|c| c == "TCP")).unwrap();
        assert_eq!(tcp.cells[4], "93.184.216.34:443");
        assert_eq!(tcp.cells[5], "Установлено");
        assert_eq!(tcp.cells[6], "—", "no ETW, no invented speed");
        assert_eq!(tcp.pids, [42]);
        let found = conn_rows(&d, &ctx, "93.184");
        assert_eq!(found.iter().filter(|r| !r.header).count(), 1);
    }
}
