//! Defender state/threat polling, toggle actions, exclusions, and restore commands.

use super::ops::{
    dispatch_op, hvci_needs_restart, is_defender_uri, is_hvci_running_services, quote_win_arg,
    valid_exclusion,
};
use super::status::{
    cfa_on, edge_pua_on, edge_smartscreen_on, fw_domain, fw_private, fw_public, hvci_on,
    hvci_running, pua_on, smartscreen_on,
};
use super::verdict::{RestoreVerdict, restore_verdict};
use super::wmi::{wmi_bool, wmi_connect_ns, wmi_first, wmi_i32_list, wmi_str, wmi_str_list, wmi_u8};
use super::*;
use std::sync::atomic::Ordering::SeqCst;

pub(super) fn read_defender() {
    if DEF_READING.swap(true, SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let mut st = DefState::default();
        if let Some(svc) = wmi_connect_ns(DEFENDER_NS) {
            if let Some(cs) = wmi_first(&svc, "SELECT IsTamperProtected, RealTimeProtectionEnabled, BehaviorMonitorEnabled, IoavProtectionEnabled, AntivirusSignatureVersion FROM MSFT_MpComputerStatus") {
                st.available = true;
                st.tamper = wmi_bool(&cs, "IsTamperProtected").unwrap_or(false);
                st.realtime = wmi_bool(&cs, "RealTimeProtectionEnabled");
                st.behavior = wmi_bool(&cs, "BehaviorMonitorEnabled");
                st.ioav = wmi_bool(&cs, "IoavProtectionEnabled");
                st.version = wmi_str(&cs, "AntivirusSignatureVersion");
            }
            if let Some(pr) = wmi_first(&svc, "SELECT DisableRealtimeMonitoring, DisableBehaviorMonitoring, DisableIOAVProtection, DisableScriptScanning, MAPSReporting, SubmitSamplesConsent, PUAProtection, EnableControlledFolderAccess, ExclusionPath FROM MSFT_MpPreference") {
                st.available = true;
                if st.realtime.is_none() { st.realtime = wmi_bool(&pr, "DisableRealtimeMonitoring").map(|off| !off); }
                if st.behavior.is_none() { st.behavior = wmi_bool(&pr, "DisableBehaviorMonitoring").map(|off| !off); }
                if st.ioav.is_none() { st.ioav = wmi_bool(&pr, "DisableIOAVProtection").map(|off| !off); }
                st.script = wmi_bool(&pr, "DisableScriptScanning").map(|off| !off);
                st.maps = wmi_u8(&pr, "MAPSReporting");
                st.samples = wmi_u8(&pr, "SubmitSamplesConsent");
                st.pua = wmi_u8(&pr, "PUAProtection");
                st.cfa = wmi_u8(&pr, "EnableControlledFolderAccess");
                st.exclusions = wmi_str_list(&pr, "ExclusionPath");
            }
        }
        // Read live running HVCI state once (does not change until reboot).
        let _ = HVCI_RUNNING.get_or_init(|| {
            let dg = wmi_connect_ns(DEVICE_GUARD_NS)?;
            let obj = wmi_first(&dg, "SELECT SecurityServicesRunning FROM Win32_DeviceGuard")?;
            wmi_i32_list(&obj, "SecurityServicesRunning").map(|list| is_hvci_running_services(&list))
        });
        *DEF.lock().unwrap() = Some(st);
        DEF_READING.store(false, SeqCst);
        ping();
    });
}
pub(super) fn def_snapshot() -> Option<DefState> {
    DEF.lock().unwrap().clone()
}
/// The newest detections out of `wevtutil ... /f:xml` (newest event first; one detection logs several events).
pub(super) fn parse(xml: &str) -> Vec<Threat> {
    let (mut seen, mut out) = (vec![], vec![]);
    for event in xml.split("<Event ").skip(1) {
        let data = |name: &str| {
            let start = format!("<Data Name='{name}'>");
            let v = event.split_once(&start).and_then(|x| x.1.split_once("</Data>")).map_or("", |x| x.0);
            v.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
        };
        let id = data("Detection ID");
        if id.is_empty() || seen.contains(&id) || out.len() == 8 {
            continue;
        }
        seen.push(id);
        let date: String = data("Detection Time").chars().take(10).collect();
        let path = data("Path");
        // one detection may list several things ("file:_a; process:_..."): the first is the file
        let first = path.split("; ").next().unwrap_or("");
        out.push(Threat { name: data("Threat Name"), date, action: data("Action Name"), quarantined: data("Action ID") == "2", path: first.split_once(":_").map_or(first, |x| x.1).to_string() });
    }
    out
}
pub(super) fn read_threats() {
    if READING.swap(true, SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        use std::os::windows::process::CommandExt;
        let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join(r"System32\wevtutil.exe");
        let args = ["qe", "Microsoft-Windows-Windows Defender/Operational", "/q:*[System[(EventID=1116 or EventID=1117)]]", "/c:100", "/rd:true", "/f:xml", "/uni:true"];
        // A failed read (no such channel, refused, wevtutil missing) is
        // Err, never an empty list that would read as "no threats".
        let read = winrust_common::run::output(std::process::Command::new(exe).args(args).creation_flags(NO_WINDOW), std::time::Duration::from_secs(30))
            .ok().filter(|o| o.status.success()).map(|o| o.stdout);
        *THREATS.lock().unwrap() = Some(match read {
            Some(xml) => {
                let wide: Vec<u16> = xml.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                Ok(parse(&String::from_utf16_lossy(&wide)))
            }
            None => Err(()),
        });
        READING.store(false, SeqCst);
        ping();
    });
}
/// False when not a Defender link or Windows refused: caller says so.
pub(crate) fn open_uri(hwnd: HWND, uri: &str) -> bool {
    if !is_defender_uri(uri) { return false; }
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    unsafe { ShellExecuteW(hwnd, wide("open").as_ptr(), wide(uri).as_ptr(), null(), null(), SW_SHOWNORMAL) as isize > 32 }
}
pub(super) fn open_failed() -> String { t!("Не удалось открыть страницу Windows Defender", "Could not open the Windows Defender page", zh: "无法打开 Windows Defender 页面", tw: "無法開啟 Windows Defender 頁面").into() }
pub(super) fn open_failed_note() { note(open_failed()); }
pub(super) fn blocked_text() -> String {
    t!("Заблокировано политикой или защитой от подделки", "Blocked by policy or Tamper Protection", ja: "ポリシーまたは改ざん防止でブロックされました", pt: "Bloqueado por política ou proteção contra violação", zh: "被策略或篡改防护阻止", es: "Bloqueado por directiva o protección contra alteraciones", de: "Durch Richtlinie oder Manipulationsschutz blockiert", fr: "Bloqué par une stratégie ou la protection contre les falsifications", tr: "İlke veya kurcalama koruması tarafından engellendi", tw: "已遭原則或竄改防護封鎖", ko: "정책 또는 변조 방지로 차단됨", uk: "Заблоковано політикою або захистом від підробки").into()
}
/// A switch whose state could not be read says so on click, never guesses.
fn unknown_note() {
    note(t!("Состояние неизвестно: не удалось прочитать текущее значение, ничего не изменено", "Status unknown: the current value could not be read, nothing was changed", zh: "状态未知：无法读取当前值，没有做任何更改", tw: "狀態未知：無法讀取目前值，沒有做任何變更", uk: "Стан невідомий: не вдалося прочитати поточне значення, нічого не змінено").into());
}
pub(crate) fn toggle(op: Op) {
    let applied = t!("Применено", "Applied", ja: "適用しました", pt: "Aplicado", zh: "已应用", es: "Aplicado", de: "Übernommen", fr: "Appliqué", tr: "Uygulandı", tw: "已套用", ko: "적용됨", uk: "Застосовано").to_string();
    match op {
        Op::FwDomain => match fw_domain() { Some(on) => dispatch_op(SecOp::Firewall { profile: 1, on: !on }, applied, blocked_text()), None => unknown_note() },
        Op::FwPrivate => match fw_private() { Some(on) => dispatch_op(SecOp::Firewall { profile: 2, on: !on }, applied, blocked_text()), None => unknown_note() },
        Op::FwPublic => match fw_public() { Some(on) => dispatch_op(SecOp::Firewall { profile: 4, on: !on }, applied, blocked_text()), None => unknown_note() },
        Op::SmartScreen => {
            if sys::dword(HKEY_LOCAL_MACHINE, SYSTEM_POL, "EnableSmartScreen") == Some(0) {
                note(blocked_text());
            } else if let Some(on) = smartscreen_on() {
                dispatch_op(SecOp::SmartScreen(!on), applied, blocked_text());
            } else {
                unknown_note();
            }
        }
        Op::Pua => match pua_on() { Some(on) => dispatch_op(SecOp::MpU8 { prop: "PUAProtection", value: u8::from(!on) }, applied, blocked_text()), None => unknown_note() },
        Op::Cfa => match cfa_on() { Some(on) => dispatch_op(SecOp::MpU8 { prop: "EnableControlledFolderAccess", value: u8::from(!on) }, applied, blocked_text()), None => unknown_note() },
        Op::MemoryIntegrity => {
            if let Some(on) = hvci_on() {
                let target = !on;
                let msg = if hvci_needs_restart(Some(target), hvci_running()) {
                    t!("Применено — требуется перезагрузка", "Applied — restart required", ja: "適用しました — 再起動が必要です", pt: "Aplicado — reinicialização necessária", zh: "已应用 — 需要重启", es: "Aplicado — es necesario reiniciar", de: "Übernommen — Neustart erforderlich", fr: "Appliqué — redémarrage requis", tr: "Uygulandı — yeniden başlatma gerekiyor", tw: "已套用 — 需要重新啟動", ko: "적용됨 — 다시 시작 필요", uk: "Застосовано — потрібне перезавантаження").into()
                } else {
                    t!("Применено — перезагрузка не требуется", "Applied — no restart needed", ja: "適用しました — 再起動は不要です", pt: "Aplicado — não precisa reiniciar", zh: "已应用 — 无需重启", es: "Aplicado — no es necesario reiniciar", de: "Übernommen — kein Neustart nötig", fr: "Appliqué — aucun redémarrage requis", tr: "Uygulandı — yeniden başlatma gerekmiyor", tw: "已套用 — 無需重新啟動", ko: "적용됨 — 다시 시작 불필요", uk: "Застосовано — перезавантаження не потрібне").into()
                };
                dispatch_op(SecOp::MemoryIntegrity(target), msg, blocked_text());
            } else {
                unknown_note();
            }
        }
        Op::EdgeSmartScreen => {
            if sys::dword(HKEY_LOCAL_MACHINE, EDGE_POL, "SmartScreenEnabled").is_some() {
                note(blocked_text());
            } else if let Some(on) = edge_smartscreen_on() {
                let want = u32::from(!on);
                let ok = sys::set_hkcu_dword(EDGE_SMARTSCREEN_KEY, "", want)
                    && sys::dword(HKEY_CURRENT_USER, EDGE_SMARTSCREEN_KEY, "") == Some(want);
                note(if ok { applied } else { blocked_text() });
            } else {
                unknown_note();
            }
        }
        Op::EdgePua => {
            if sys::dword(HKEY_LOCAL_MACHINE, EDGE_POL, "SmartScreenPuaEnabled").is_some() {
                note(blocked_text());
            } else if let Some(on) = edge_pua_on() {
                let want = u32::from(!on);
                let ok = sys::set_hkcu_dword(EDGE_PUA_KEY, "", want)
                    && sys::dword(HKEY_CURRENT_USER, EDGE_PUA_KEY, "") == Some(want);
                note(if ok { applied } else { blocked_text() });
            } else {
                unknown_note();
            }
        }
        _ => {}
    }
}
pub(crate) fn toggle_defender(hwnd: HWND, kind: &str) {
    let Some(def) = def_snapshot().filter(|d| d.available) else {
        unknown_note();
        if !open_uri(hwnd, "windowsdefender://threatsettings/") { note(open_failed()); } return;
    };
    if def.tamper {
        note(t!("Защита от подделки включена: откройте Безопасность Windows", "Tamper Protection is on: change it in Windows Security", ja: "改ざん防止がオンです: Windows セキュリティで変更してください", pt: "Proteção contra violação ativa: altere no Segurança do Windows", zh: "篡改防护已开启：请在 Windows 安全中心中更改", es: "Protección contra alteraciones activada: cámbialo en Seguridad de Windows", de: "Manipulationsschutz ist aktiv: in Windows-Sicherheit ändern", fr: "Protection contre les falsifications active : modifiez-la dans Sécurité Windows", tr: "Kurcalama koruması açık: Windows Güvenliği'nde değiştir", tw: "竄改防護已開啟：請在 Windows 安全性中變更", ko: "변조 방지가 켜져 있음: Windows 보안에서 변경하세요", uk: "Захист від підробки увімкнено: відкрийте Безпеку Windows").into());
        if !open_uri(hwnd, "windowsdefender://threatsettings/") { note(open_failed()); } return;
    }
    let applied = t!("Применено", "Applied", ja: "適用しました", pt: "Aplicado", zh: "已应用", es: "Aplicado", de: "Übernommen", fr: "Appliqué", tr: "Uygulandı", tw: "已套用", ko: "적용됨", uk: "Застосовано").to_string();
    let op = match kind {
        "realtime" => def.realtime.map(|on| SecOp::MpBool { prop: "DisableRealtimeMonitoring", value: on }),
        "behavior" => def.behavior.map(|on| SecOp::MpBool { prop: "DisableBehaviorMonitoring", value: on }),
        "ioav" => def.ioav.map(|on| SecOp::MpBool { prop: "DisableIOAVProtection", value: on }),
        "script" => def.script.map(|on| SecOp::MpBool { prop: "DisableScriptScanning", value: on }),
        "maps" => def.maps.map(|v| SecOp::MpU8 { prop: "MAPSReporting", value: match v { 0 => 2, _ => 0 } }),
        "samples" => def.samples.map(|v| SecOp::MpU8 { prop: "SubmitSamplesConsent", value: match v { 1 | 3 => 2, _ => 1 } }),
        _ => None,
    };
    if let Some(op) = op {
        dispatch_op(op, applied, blocked_text());
    } else {
        unknown_note();
        if !open_uri(hwnd, "windowsdefender://threatsettings/") { note(open_failed()); }
    }
}
pub(crate) fn add_exclusion(path: String) {
    if !valid_exclusion(&path) {
        note(t!("Исключение не добавлено: недопустимый путь", "Exclusion not added: invalid path", zh: "未添加排除项：路径无效", tw: "未新增排除項目：路徑無效", uk: "Виключення не додано: неприпустимий шлях").into());
        return;
    }
    dispatch_op(
        SecOp::AddExclusion(path),
        t!("Исключение добавлено", "Exclusion added", ja: "除外を追加しました", pt: "Exclusão adicionada", zh: "已添加排除项", es: "Exclusión añadida", de: "Ausschluss hinzugefügt", fr: "Exclusion ajoutée", tr: "Dışlama eklendi", tw: "已新增排除項目", ko: "제외 항목이 추가됨", uk: "Виключення додано").into(),
        blocked_text(),
    );
}

pub(crate) fn remove_exclusion(path: String) {
    if !valid_exclusion(&path) {
        note(t!("Исключение не удалено: недопустимый путь", "Exclusion not removed: invalid path", zh: "未移除排除项：路径无效", tw: "未移除排除項目：路徑無效", uk: "Виключення не видалено: неприпустимий шлях").into());
        return;
    }
    dispatch_op(
        SecOp::RemoveExclusion(path),
        t!("Исключение удалено", "Exclusion removed", ja: "除外を削除しました", pt: "Exclusão removida", zh: "已移除排除项", es: "Exclusión eliminada", de: "Ausschluss entfernt", fr: "Exclusion supprimée", tr: "Dışlama kaldırıldı", tw: "已移除排除項目", ko: "제외 항목이 제거됨", uk: "Виключення видалено").into(),
        blocked_text(),
    );
}

/// Puts a quarantined file back (administrator only, so UAC). "Restored"
/// needs MpCmdRun success and the file newly there; anything else is said.
pub(crate) fn restore(path: String) {
    std::thread::spawn(move || {
        use windows_sys::Win32::{
            Foundation::CloseHandle,
            System::Threading::{GetExitCodeProcess, WaitForSingleObject},
            UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        };
        let before = std::path::Path::new(&path).is_file();
        let exe = std::path::PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_default()).join(r"Windows Defender\MpCmdRun.exe");
        let (verb, exe, args) = (wide("runas"), wide(&exe.to_string_lossy()), wide(&format!("-Restore -FilePath {}", quote_win_arg(&path))));
        let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        (info.lpVerb, info.lpFile, info.lpParameters) = (verb.as_ptr(), exe.as_ptr(), args.as_ptr());
        // cancelled (1223) / launch refused / timeout / exit code stay apart:
        // "cancelled or gone from quarantine" must not cover all of them
        let mut exit_ok = None;
        let mut why = 0u32; // 1 cancelled, 2 launch refused, 3 timed out
        unsafe {
            if ShellExecuteExW(&mut info) == 0 || info.hProcess.is_null() {
                why = if windows_sys::Win32::Foundation::GetLastError() == 1223 { 1 } else { 2 };
            } else {
                if WaitForSingleObject(info.hProcess, 120_000) == windows_sys::Win32::Foundation::WAIT_OBJECT_0 {
                    let mut code = 1u32;
                    if GetExitCodeProcess(info.hProcess, &mut code) != 0 {
                        exit_ok = Some(code == 0);
                    }
                } else {
                    why = 3;
                }
                CloseHandle(info.hProcess);
            }
        }
        forget();
        let after = std::path::Path::new(&path).is_file();
        note(match restore_verdict(exit_ok, before, after) {
            RestoreVerdict::Restored => t!("Файл восстановлен", "File restored", ja: "ファイルを復元しました", pt: "Arquivo restaurado", zh: "文件已还原", es: "Archivo restaurado", de: "Datei wiederhergestellt", fr: "Fichier restauré", tr: "Dosya geri yüklendi", tw: "檔案已還原", ko: "파일을 복원했습니다", uk: "Файл відновлено"),
            RestoreVerdict::AlreadyThere => t!("Файл уже был на месте: восстановление не подтверждено", "The file was already there: the restore is not verified", zh: "文件原本就在那里：还原未得到确认", tw: "檔案原本就在那裡：還原未得到確認", uk: "Файл уже був на місці: відновлення не підтверджено"),
            RestoreVerdict::Unverified => t!("Файл на месте, но MpCmdRun не сообщил об успехе: восстановление не подтверждено", "The file is there, but MpCmdRun did not report success: the restore is not verified", zh: "文件已在那里，但 MpCmdRun 未报告成功：还原未得到确认", tw: "檔案已在那裡，但 MpCmdRun 未報告成功：還原未得到確認", uk: "Файл на місці, але MpCmdRun не повідомив про успіх: відновлення не підтверджено"),
            RestoreVerdict::NotRestored => match why {
                1 => t!("Не восстановлено: запрос администратора отменён", "Not restored: the administrator prompt was cancelled", zh: "未还原：已取消管理员确认", tw: "未還原：已取消系統管理員確認", uk: "Не відновлено: запит адміністратора скасовано"),
                2 => t!("Не восстановлено: Windows отказала в запуске MpCmdRun", "Not restored: Windows refused to launch MpCmdRun", zh: "未还原：Windows 拒绝启动 MpCmdRun", tw: "未還原：Windows 拒絕啟動 MpCmdRun", uk: "Не відновлено: Windows відмовила в запуску MpCmdRun"),
                3 => t!("Не подтверждено: MpCmdRun не завершился за 2 минуты и может ещё работать", "Not verified: MpCmdRun did not finish within 2 minutes and may still be running", zh: "未确认：MpCmdRun 2 分钟还没结束，可能还在运行", tw: "未確認：MpCmdRun 2 分鐘還沒結束，可能還在執行", uk: "Не підтверджено: MpCmdRun не завершився за 2 хвилини і може ще працювати"),
                _ => t!("Не восстановлено: MpCmdRun сообщил об ошибке, файла может уже не быть в карантине", "Not restored: MpCmdRun reported an error; the file may no longer be in quarantine", zh: "未还原：MpCmdRun 报告出错，文件可能已不在隔离区", tw: "未還原：MpCmdRun 回報出錯，檔案可能已不在隔離區", uk: "Не відновлено: MpCmdRun повідомив про помилку; файлу може вже не бути в карантині"),
            },
        }.into());
    });
}

/// Runs MpCmdRun in the background, one at a time, and says in the bottom bar how it ended.
pub(crate) fn defender(args: Vec<String>) {
    if BUSY.swap(true, SeqCst) {
        note(t!("Уже выполняется…", "Already working…", zh: "正在进行…", tw: "正在進行…", uk: "Уже виконується…").into());
        return;
    }
    std::thread::spawn(move || {
        use std::os::windows::process::CommandExt;
        let exe = std::path::PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_default()).join(r"Windows Defender\MpCmdRun.exe");
        // a scan/update may legitimately run long; an hour is the hang line, not a budget
        let ran = winrust_common::run::status(std::process::Command::new(exe).args(&args).creation_flags(NO_WINDOW), std::time::Duration::from_secs(3600));
        let ok = ran.as_ref().is_ok_and(|s| s.success());
        let code = ran.as_ref().ok().and_then(|s| s.code());
        BUSY.store(false, SeqCst);
        forget();
        note(match (ok, args[0].as_str()) {
            (true, "-Scan") => t!("Готово: угроз не найдено", "Done: no threats found", ja: "完了: 脅威は見つかりませんでした", pt: "Concluído: nenhuma ameaça encontrada", zh: "完成：未发现威胁", es: "Listo: no se encontraron amenazas", de: "Fertig: keine Bedrohungen gefunden", fr: "Terminé : aucune menace détectée", tr: "Tamamlandı: tehdit bulunamadı", tw: "完成：未發現威脅", ko: "완료: 위협이 없습니다", uk: "Готово: загроз не виявлено").into(),
            (true, _) => t!("Вирусные базы обновлены", "Virus definitions updated", ja: "ウイルス定義を更新しました", pt: "Definições de vírus atualizadas", zh: "病毒定义已更新", es: "Definiciones de virus actualizadas", de: "Virendefinitionen aktualisiert", fr: "Définitions de virus à jour", tr: "Virüs tanımları güncellendi", tw: "病毒定義已更新", ko: "바이러스 정의를 업데이트했습니다", uk: "Вірусні бази оновлено").into(),
            (false, _) => match code { Some(c) => tf!("MpCmdRun завершился с кодом {}: найдены угрозы или ошибка, откройте окно защиты", "MpCmdRun ended with code {}: threats found or an error, open the protection window", zh: "MpCmdRun 以代码 {} 结束：发现威胁或出错，请打开保护窗口", tw: "MpCmdRun 以代碼 {} 結束：發現威脅或出錯，請開啟保護視窗", uk: "MpCmdRun завершився з кодом {}: знайдено загрози або помилка, відкрийте вікно захисту", c), None => t!("MpCmdRun не запустился или не завершился за час: откройте окно защиты", "MpCmdRun never started or did not finish within an hour: open the protection window", zh: "MpCmdRun 没启动起来或一小时还没结束：请打开保护窗口", tw: "MpCmdRun 沒啟動起來或一小時還沒結束：請開啟保護視窗", uk: "MpCmdRun не запустився або не завершився за годину: відкрийте вікно захисту").into() },
        });
    });
    ping();
}

