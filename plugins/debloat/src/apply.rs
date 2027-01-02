use crate::catalog::{DEF_PROCS, Group, HOSTS_BEGIN, UPD_TASKS, WINGET_TASK, regs, services, upd_services};
use crate::elevate::{ElevateError, run_elevated};
use crate::items::{
    apply_defender, apply_dns, apply_regs, apply_services, apply_tasks_found, apply_updaters,
    can_replace_updaters, note_system,
};
use crate::journal::{Log, open_journal};
use crate::probe::{
    defender_exclusions, defender_paths, elevated, flush_out, has_winget,
    hosts_path, read_hosts, reg_is_user, system_undo_path, task_enabled, tasks, user_undo_path,
};
use std::{fs, io};
use winrust_common::{
    t, tf,
    tweaks::{TELEMETRY_TASKS, bg_regs, ntfs_regs, vbs_regs},
};

/// Unelevated probe of the updaters group: how many system items would
/// change (each named), without touching anything. No winget, no prompt:
/// the original refusal stands, updaters stay on.
fn probe_updaters(log: &mut Log) -> Result<(u32, u32), String> {
    can_replace_updaters(has_winget())?;
    let found = std::thread::spawn(|| tasks(UPD_TASKS));
    let (_, s1) = apply_services(&upd_services(), log, false)?;
    let (_, s2) = apply_tasks_found(found.join().unwrap_or_default(), log, false)?;
    let winget_task = task_enabled(WINGET_TASK).is_none();
    if winget_task {
        note_system(WINGET_TASK);
    }
    Ok((0, s1 + s2 + winget_task as u32))
}

/// Unelevated probe of the Defender group: exclusions not yet present.
fn probe_defender() -> Result<(u32, u32), String> {
    let have = defender_exclusions()?;
    let mut waiting = 0;
    for path in defender_paths() {
        if !have.contains(&path.to_lowercase()) {
            waiting += 1;
            note_system(&path);
        }
    }
    for proc in DEF_PROCS {
        if !have.contains(&proc.to_lowercase()) {
            waiting += 1;
            note_system(proc);
        }
    }
    Ok((0, waiting))
}

/// Unelevated probe of the DNS group: is our hosts block already there?
fn probe_dns() -> Result<(u32, u32), String> {
    let path = hosts_path();
    let text = match read_hosts(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    if text.contains(HOSTS_BEGIN) {
        println!("{}", t!("пропуск hosts: блок уже на месте", "skip   hosts: the block is already there", ja: "スキップ hosts: ブロックはすでにあります", pt: "ignorar hosts: o bloco já está lá", zh: "跳过   hosts：该区块已存在", es: "omite  hosts: el bloque ya está", de: "überspr. hosts: Der Block ist bereits vorhanden", fr: "ignoré   hosts : le blocage est déjà en place", tr: "atla   hosts: engelleme zaten var", tw: "略過   hosts：封鎖區塊已存在", ko: "건너뜀 hosts: 블록이 이미 있습니다", uk: "пропуск hosts: блок уже на місці"));
        Ok((0, 0))
    } else {
        note_system("hosts");
        Ok((0, 1))
    }
}

/// What one group did in this process: items that failed, and system items
/// still waiting for the one administrator confirmation (unelevated only).
struct Outcome {
    failed: u32,
    system_waiting: u32,
}

/// Applies one group in this process. Elevated: everything, as the original.
/// Standard user: the per-user (HKCU) items now, system items counted and
/// named for the elevated re-run — never silently dropped. `system_only` is
/// that re-run: only the system items, no per-user rescan.
/// One slimming group (slim.rs): its services (system items) plus its
/// registry values; a system-only re-run skips the per-user values the
/// unelevated run already applied.
fn apply_slim(svcs: Vec<(&str, &str)>, regs: Vec<crate::slim::Reg>, log: &mut Log, admin: bool, system_only: bool) -> Result<(u32, u32), String> {
    let (f1, s1) = apply_services(&svcs, log, admin)?;
    let list: Vec<_> = if system_only { regs.into_iter().filter(|r| !reg_is_user(r.0)).collect() } else { regs };
    let (f2, s2) = apply_regs(&list, log, admin)?;
    Ok((f1 + f2, s1 + s2))
}

fn apply_one(g: Group, system_only: bool) -> Result<Outcome, String> {
    let admin = elevated();
    if system_only && !admin {
        return Err(t!("системная часть требует прав администратора", "the system part needs administrator rights", ja: "システム部分には管理者権限が必要です", pt: "a parte de sistema precisa de direitos de administrador", zh: "系统部分需要管理员权限", es: "la parte de sistema necesita derechos de administrador", de: "der Systemteil braucht Administratorrechte", fr: "la partie système demande des droits d’administrateur", tr: "sistem kısmı yönetici hakları ister", tw: "系統部分需要系統管理員權限", ko: "시스템 부분에는 관리자 권한이 필요합니다", uk: "системна частина потребує прав адміністратора").into());
    }
    let user_path = if !system_only && g.has_user_items() {
        Some(user_undo_path(g).ok_or_else(|| t!("не найдена папка пользователя для файла отмены", "no user folder found for the undo file", ja: "取り消しファイル用のユーザー フォルダーが見つかりません", pt: "nenhuma pasta do usuário encontrada para o arquivo de desfazer", zh: "找不到用于撤销文件的用户文件夹", es: "no se encontró la carpeta del usuario para el archivo de deshacer", de: "kein Benutzerordner für die Rückgängig-Datei gefunden", fr: "aucun dossier utilisateur trouvé pour le fichier d’annulation", tr: "geri alma dosyası için kullanıcı klasörü bulunamadı", tw: "找不到用於還原檔案的使用者資料夾", ko: "실행 취소 파일을 위한 사용자 폴더를 찾을 수 없습니다", uk: "не знайдено папку користувача для файлу скасування").to_string())?)
    } else {
        None
    };
    let system_path = system_undo_path(g);
    let user = user_path.as_deref().map(|p| open_journal(p, false)).transpose()?;
    // unelevated runs never touch the protected journal, not even to create it
    let system = if admin { Some(open_journal(&system_path, true)?) } else { None };
    let mut log = Log { user, system };
    // slow enumeration (schtasks) runs in the background while the fast
    // per-user and registry items are applied in the foreground
    let telemetry = matches!(g, Group::Base | Group::Telemetry).then(|| std::thread::spawn(|| tasks(TELEMETRY_TASKS)));
    let result = (|| -> Result<(u32, u32), String> {
        Ok(match g {
            Group::Base => {
                let (f1, s1) = apply_services(&services(), &mut log, admin)?;
                let all = regs();
                let list: Vec<_> = if system_only {
                    all.into_iter().filter(|r| !reg_is_user(r.0)).collect()
                } else {
                    all
                };
                let (f2, s2) = apply_regs(&list, &mut log, admin)?;
                // a task this Windows refuses to disable is printed, but must not fail the install
                let found = telemetry.map(|h| h.join().unwrap_or_default()).unwrap_or_default();
                let (_, s3) = apply_tasks_found(found, &mut log, admin)?;
                (f1 + f2, s1 + s2 + s3)
            }
            Group::Updaters if admin => (apply_updaters(&mut log)?, 0),
            Group::Updaters => probe_updaters(&mut log)?,
            Group::Defender if admin => (apply_defender(&mut log)?, 0),
            Group::Defender => probe_defender()?,
            Group::Ntfs => apply_regs(&ntfs_regs(), &mut log, admin)?,
            Group::Dns if admin => (apply_dns(&mut log)?, 0),
            Group::Dns => probe_dns()?,
            Group::Background => {
                let all = bg_regs();
                let list: Vec<_> = if system_only {
                    all.into_iter().filter(|r| !reg_is_user(r.0)).collect()
                } else {
                    all
                };
                apply_regs(&list, &mut log, admin)?
            }
            Group::Vbs => apply_regs(&vbs_regs(), &mut log, admin)?,
            Group::Promo => apply_slim(vec![], crate::slim::promo_regs(), &mut log, admin, system_only)?,
            Group::Telemetry => {
                let (f1, s1) = apply_slim(crate::slim::telemetry_services(), crate::slim::telemetry_regs(), &mut log, admin, system_only)?;
                let found = telemetry.map(|h| h.join().unwrap_or_default()).unwrap_or_default();
                let (_, s3) = apply_tasks_found(found, &mut log, admin)?;
                (f1, s1 + s3)
            }
            Group::Ai => apply_slim(crate::slim::ai_services(), crate::slim::ai_regs(), &mut log, admin, system_only)?,
            Group::Bing => apply_slim(vec![], crate::slim::bing_regs(), &mut log, admin, system_only)?,
            Group::Perf => {
                let (f, s) = apply_slim(vec![], crate::perf::perf_regs(), &mut log, admin, system_only)?;
                // Immediate memory part: drop the standby cache once
                // (needs the administrator rights this run already has;
                // the cache rebuilds itself, so undo has nothing to do).
                // unelevated: the purge is a system item still waiting, so the
                // elevated re-run happens even when every registry value is set
                if admin {
                    let purged = winrust_common::mem::purge_standby().is_ok();
                    if !purged {
                        println!("{}", t!("失败    释放待机缓存：系统拒绝", "FAILED  standby cache purge: Windows refused", zh: "失败    释放待机缓存：系统拒绝", tw: "失敗    釋放待機快取：系統拒絕", uk: "ПОМИЛКА  звільнення резервного кешу: Windows відмовила"));
                    }
                    (f + u32::from(!purged), s)
                } else { (f, s + 1) }
            }
        })
    })();
    drop(log);
    // nothing was changed in a journal (all already set, or an error before the
    // first change): remove it, so the group does not show as applied on its account
    let mut saved = vec![];
    for path in [user_path, admin.then_some(system_path)].into_iter().flatten() {
        if fs::metadata(&path).is_ok_and(|m| m.len() == 0) {
            let _ = fs::remove_file(&path);
        } else if path.is_file() {
            saved.push(path.display().to_string());
        }
    }
    let (failed, system_waiting) = result?;
    if saved.is_empty() {
        if system_waiting == 0 {
            println!("{}", t!("\nНичего не изменено, файл отмены не записан.", "\nNothing was changed, so no undo file was written.", ja: "\n何も変更されなかったため、取り消しファイルは書き込まれませんでした。", pt: "\nNada foi alterado, portanto nenhum arquivo de desfazer foi gravado.", zh: "\n未更改任何内容，因此未写入撤销文件。", es: "\nNo se cambió nada, así que no se escribió ningún archivo de deshacer.", de: "\nEs wurde nichts geändert, daher wurde keine Rückgängig-Datei geschrieben.", fr: "\nRien n’a été modifié, aucun fichier d’annulation n’a donc été écrit.", tr: "\nHiçbir şey değişmedi, bu yüzden geri alma dosyası yazılmadı.", tw: "\n未變更任何項目，因此未寫入還原檔案。", ko: "\n변경된 항목이 없어 실행 취소 파일을 쓰지 않았습니다.", uk: "\nНічого не змінено, файл скасування не записано."));
        }
    } else {
        println!("{}", tf!("\nИнформация для отмены сохранена в {}. Некоторые изменения вступят в силу после перезагрузки или выхода из учётной записи.", "\nUndo information saved to {}. Some changes need a reboot or sign-out.", ja: "\n元に戻す情報を {} に保存しました。一部の変更は再起動またはサインアウト後に有効になります。", pt: "\nInformações de desfazer salvas em {}. Algumas alterações exigem reiniciar ou sair da conta.", zh: "\n撤销信息已保存到 {}。部分更改需要重启或注销后生效。", es: "\nInformación para deshacer guardada en {}. Algunos cambios necesitan reiniciar o cerrar sesión.", de: "\nRückgängig-Informationen in {} gespeichert. Einige Änderungen erfordern einen Neustart oder eine Abmeldung.", fr: "\nInformations d’annulation enregistrées dans {}. Certaines modifications nécessitent un redémarrage ou une déconnexion.", tr: "\nGeri alma bilgisi {} konumuna kaydedildi. Bazı değişiklikler için yeniden başlatma veya oturumu kapatma gerekir.", tw: "\n還原資訊已儲存至 {}。部分變更需要重新啟動或登出後生效。", uk: "\nДані для скасування збережено у {}. Деякі зміни набудуть чинності після перезавантаження або виходу з облікового запису.", saved.join(", ")));
    }
    flush_out();
    Ok(Outcome { failed, system_waiting })
}

/// The one administrator confirmation for the waiting system items of
/// `groups`, as an elevated re-run of this exe doing only those items.
fn elevate_apply(groups: &[Group]) -> Result<(), String> {
    let mut args = vec!["--apply-system".to_string()];
    args.extend(groups.iter().map(|g| g.name().to_string()));
    match run_elevated(&args) {
        Ok(0) => Ok(()),
        Ok(code) => Err(tf!("системная часть завершилась с ошибкой (код {code}); обычные пункты уже выполнены, системные — частично или нет, см. вывод выше", "the system part finished with an error (code {code}); per-user items are done, system items partly or not at all, see the output above", ja: "システム部分がエラーで終了しました (コード {code})。ユーザー項目は完了、システム項目は一部または未完了です。上記の出力を参照してください", pt: "a parte de sistema terminou com erro (código {code}); itens do usuário feitos, itens de sistema em parte ou não, veja a saída acima", zh: "系统部分以错误结束（代码 {code}）；普通项已完成，系统项部分完成或未完成，见上方输出", es: "la parte de sistema terminó con error (código {code}); elementos del usuario hechos, elementos de sistema en parte o nada, ver la salida de arriba", de: "der Systemteil endete mit einem Fehler (Code {code}); Benutzereinträge sind erledigt, Systemeinträge teilweise oder gar nicht, siehe Ausgabe oben", fr: "la partie système s’est terminée en erreur (code {code}) ; éléments utilisateur faits, éléments système en partie ou pas du tout, voir la sortie ci-dessus", tr: "sistem kısmı hatayla bitti (kod {code}); kullanıcı öğeleri tamam, sistem öğeleri kısmen veya hiç, yukarıdaki çıktıya bakın", tw: "系統部分以錯誤結束（代碼 {code}）；普通項目已完成，系統項目部分完成或未完成，見上方輸出", ko: "시스템 부분이 오류로 끝났습니다(코드 {code}). 사용자 항목은 완료, 시스템 항목은 일부 또는 미완료입니다. 위 출력을 참조하세요", uk: "системна частина завершилася з помилкою (код {code}); користувацькі пункти виконано, системні — частково або ні, див. вивід вище")),
        Err(ElevateError::Cancelled) => Err(t!("подтверждение администратора отменено: обычные пункты выполнены, системные пункты не выполнены", "administrator confirmation was cancelled: per-user items are done, system items were not done", ja: "管理者確認がキャンセルされました: ユーザー項目は完了、システム項目は未実行です", pt: "a confirmação de administrador foi cancelada: itens do usuário feitos, itens de sistema não foram feitos", zh: "管理员确认已取消：普通项已完成，系统项未执行", es: "la confirmación de administrador se canceló: elementos del usuario hechos, elementos de sistema no se hicieron", de: "die Administratorbestätigung wurde abgebrochen: Benutzereinträge erledigt, Systemeinträge wurden nicht ausgeführt", fr: "la confirmation d’administrateur a été annulée : éléments utilisateur faits, éléments système non faits", tr: "yönetici onayı iptal edildi: kullanıcı öğeleri tamam, sistem öğeleri yapılmadı", tw: "系統管理員確認已取消：普通項目已完成，系統項目未執行", ko: "관리자 확인이 취소되었습니다. 사용자 항목은 완료, 시스템 항목은 수행되지 않았습니다", uk: "підтвердження адміністратора скасовано: користувацькі пункти виконано, системні пункти не виконано").into()),
        Err(ElevateError::Failed(e)) => Err(tf!("не удалось запустить системную часть от администратора: {e}; системные пункты не выполнены", "could not start the system part as administrator: {e}; system items were not done", ja: "システム部分を管理者として開始できませんでした: {e}。システム項目は未実行です", pt: "não foi possível iniciar a parte de sistema como administrador: {e}; itens de sistema não foram feitos", zh: "无法以管理员身份启动系统部分：{e}；系统项未执行", es: "no se pudo iniciar la parte de sistema como administrador: {e}; elementos de sistema no se hicieron", de: "der Systemteil konnte nicht als Administrator gestartet werden: {e}; Systemeinträge wurden nicht ausgeführt", fr: "impossible de démarrer la partie système en tant qu’administrateur : {e} ; éléments système non faits", tr: "sistem kısmı yönetici olarak başlatılamadı: {e}; sistem öğeleri yapılmadı", tw: "無法以系統管理員身分啟動系統部分：{e}；系統項目未執行", ko: "시스템 부분을 관리자로 시작할 수 없습니다: {e}. 시스템 항목은 수행되지 않았습니다", uk: "не вдалося запустити системну частину від адміністратора: {e}; системні пункти не виконано")),
    }
}

fn failed_error(failed: u32, admin: bool) -> String {
    if admin { tf!("не удалось применить изменения: {failed} (запустите от администратора)", "{failed} change(s) failed (run as administrator)", ja: "{failed} 件の変更に失敗しました (管理者として実行してください)", pt: "falha em {failed} alteração(ões) (execute como administrador)", zh: "{failed} 项更改失败（请以管理员身份运行）", es: "fallaron {failed} cambio(s) (ejecuta como administrador)", de: "{failed} Änderung(en) fehlgeschlagen (als Administrator ausführen)", fr: "{failed} modification(s) échouée(s) (exécutez en tant qu’administrateur)", tr: "{failed} değişiklik başarısız (yönetici olarak aç)", tw: "{failed} 項變更失敗（請以系統管理員身分執行）", uk: "не вдалося застосувати зміни: {failed} (запустіть від імені адміністратора)") } else { tf!("не удалось применить изменения: {failed}", "{failed} change(s) failed", ja: "{failed} 件の変更に失敗しました", pt: "falha em {failed} alteração(ões)", zh: "{failed} 项更改失败", es: "fallaron {failed} cambio(s)", de: "{failed} Änderung(en) fehlgeschlagen", fr: "{failed} modification(s) échouée(s)", tr: "{failed} değişiklik başarısız", tw: "{failed} 項變更失敗", ko: "{failed}개 변경 실패", uk: "не вдалося застосувати зміни: {failed}") }
}

/// Applies the groups: per-user items in this process, then — only if system
/// items are actually waiting — one administrator confirmation for all of
/// them together. Nothing waiting, no prompt.
pub(crate) fn apply_many(groups: &[Group]) -> Result<(), String> {
    let admin = elevated();
    let mut failed = 0;
    let mut waiting: Vec<Group> = vec![];
    let mut first_err: Option<String> = None;
    for &g in groups {
        match apply_one(g, false) {
            Ok(outcome) => {
                failed += outcome.failed;
                if outcome.system_waiting > 0 {
                    waiting.push(g);
                }
            }
            Err(e) => { first_err.get_or_insert(e); }
        }
    }
    if !admin && !waiting.is_empty() {
        if let Err(e) = elevate_apply(&waiting) {
            first_err.get_or_insert(e);
        }
    }
    if let Some(e) = first_err {
        return Err(e);
    }
    if failed > 0 {
        return Err(failed_error(failed, admin));
    }
    Ok(())
}

/// The elevated re-run: system items of the groups only.
pub(crate) fn apply_system(groups: &[Group]) -> Result<(), String> {
    let mut failed = 0;
    let mut first_err: Option<String> = None;
    for &g in groups {
        match apply_one(g, true) {
            Ok(outcome) => failed += outcome.failed,
            Err(e) => { first_err.get_or_insert(e); }
        }
    }
    if let Some(e) = first_err {
        return Err(e);
    }
    if failed > 0 {
        return Err(failed_error(failed, true));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::apply_services_with;
    use std::env;
    use std::{fs::OpenOptions, path::PathBuf, sync::atomic::{AtomicU64, Ordering}};

    fn temp_log() -> (Log, PathBuf) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!("winrust-debloat-apply-{}-{id}.txt", std::process::id()));
        let f = OpenOptions::new().create(true).truncate(true).write(true).open(&path).unwrap();
        drop(f);
        let f = OpenOptions::new().create(true).append(true).open(&path).unwrap();
        (Log { user: None, system: Some((f, path.clone())) }, path)
    }

    #[test]
    fn record_truncates_failed_entry_leaving_no_phantom_undo() {
        let (mut log, path) = temp_log();
        assert_eq!(log.len(true), 0);
        let ok = log.record(r"reg|HKLM\Example|Value|-", || {
            assert_eq!(fs::read_to_string(&path).unwrap(), "reg|HKLM\\Example|Value|-\n");
            false
        }).unwrap();
        assert!(!ok);
        assert_eq!(log.len(true), 0);
        drop(log);
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn record_keeps_only_succeeded_entries() {
        let (mut log, path) = temp_log();
        assert!(log.record(r"reg|HKLM\Example|First|-", || true).unwrap());
        let after_first = log.len(true);
        assert!(!log.record(r"task|\Vendor\Update", || false).unwrap());
        assert_eq!(log.len(true), after_first);
        assert_eq!(fs::read_to_string(&path).unwrap(), "reg|HKLM\\Example|First|-\n");

        assert!(log.record("svc|DiagTrack|auto", || true).unwrap());
        drop(log);
        assert_eq!(fs::read_to_string(&path).unwrap(), "reg|HKLM\\Example|First|-\nsvc|DiagTrack|auto\n");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn apply_services_skips_stop_and_rolls_back_when_set_start_fails() {
        let (mut log, path) = temp_log();
        let mut stopped = Vec::new();
        let (failed, skipped) = apply_services_with(
            &[("FailSvc", "why")],
            &mut log,
            true,
            |_| Some("auto"),
            |_, _| false,
            |svc| {
                stopped.push(svc.to_owned());
                true
            },
        ).unwrap();
        assert_eq!((failed, skipped), (1, 0));
        assert!(stopped.is_empty());
        assert_eq!(log.len(true), 0);
        drop(log);
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
        let _ = fs::remove_file(path);

        let (mut log, path) = temp_log();
        let mut stopped = Vec::new();
        let (failed, skipped) = apply_services_with(
            &[("Missing", ""), ("AlreadyOff", ""), ("OkSvc", ""), ("FailSvc", "")],
            &mut log,
            true,
            |svc| match svc {
                "Missing" => None,
                "AlreadyOff" => Some("disabled"),
                "OkSvc" => Some("auto"),
                "FailSvc" => Some("demand"),
                _ => unreachable!(),
            },
            |svc, mode| {
                assert_eq!(mode, "disabled");
                svc == "OkSvc"
            },
            |svc| {
                stopped.push(svc.to_owned());
                true
            },
        ).unwrap();
        assert_eq!((failed, skipped), (1, 0));
        assert_eq!(stopped, ["OkSvc"]);
        drop(log);
        assert_eq!(fs::read_to_string(&path).unwrap(), "svc|OkSvc|auto\n");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn entries_route_hkcu_to_the_user_journal_and_system_to_the_protected_one() {
        let (mut log, system_path) = temp_log();
        let user_path = system_path.with_extension("user.txt");
        let f = OpenOptions::new().create(true).truncate(true).write(true).open(&user_path).unwrap();
        drop(f);
        let f = OpenOptions::new().create(true).append(true).open(&user_path).unwrap();
        log.user = Some((f, user_path.clone()));
        assert!(log.record(r"reg|HKCU\Software\Example|Value|-", || true).unwrap());
        assert!(log.record(r"reg|HKLM\SOFTWARE\Example|Value|-", || true).unwrap());
        assert!(log.record("svc|DiagTrack|auto", || true).unwrap());
        assert!(log.record("hosts|block", || true).unwrap());
        drop(log);
        assert_eq!(fs::read_to_string(&user_path).unwrap(), "reg|HKCU\\Software\\Example|Value|-\n");
        assert_eq!(
            fs::read_to_string(&system_path).unwrap(),
            "reg|HKLM\\SOFTWARE\\Example|Value|-\nsvc|DiagTrack|auto\nhosts|block\n"
        );
        let _ = fs::remove_file(user_path);
        let _ = fs::remove_file(system_path);
    }

    #[test]
    fn unelevated_services_are_skipped_not_changed_or_journaled() {
        let (mut log, path) = temp_log();
        let (failed, skipped) = apply_services_with(
            &[("OkSvc", ""), ("AlreadyOff", ""), ("Missing", "")],
            &mut log,
            false,
            |svc| match svc {
                "OkSvc" => Some("auto"),
                "AlreadyOff" => Some("disabled"),
                _ => None,
            },
            |_, _| panic!("unelevated apply must not change a service"),
            |_| panic!("unelevated apply must not stop a service"),
        ).unwrap();
        assert_eq!((failed, skipped), (0, 1));
        assert_eq!(log.len(true), 0);
        drop(log);
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
        let _ = fs::remove_file(path);
    }
}
