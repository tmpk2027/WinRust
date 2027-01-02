use crate::elevate;
use crate::scope::{found, legacy_log_dir, log_dir, note_unelevated};
use crate::{Item, edge_setup, flush_out, onedrive_setup, ps, run, task_exists};
use std::{fs, io::Write, path::PathBuf};
use winrust_common::{t, tf, tweaks::TELEMETRY_TASKS};

/// Removal bookkeeping: every item is printed and logged as it finishes
/// (flushed at once), failures counted, never reported as success.
struct Runner {
    log: fs::File,
    failed: u32,
}

impl Runner {
    fn open() -> Result<(Runner, PathBuf), String> {
        let dir = log_dir();
        fs::create_dir_all(&dir).map_err(|e| tf!("{0}: {1}", "{0}: {1}", ja: "{0}: {1}", pt: "{0}: {1}", zh: "{0}：{1}", es: "{0}: {1}", fr: "{0} : {1}", tw: "{0}：{1}", uk: "{0}: {1}", dir.display(), e))?;
        // the log lived in ProgramData before the per-user layout: carry it over once
        let legacy = legacy_log_dir().join("removed.txt");
        if !dir.join("removed.txt").exists() && legacy.is_file() && legacy != dir.join("removed.txt") {
            let _ = fs::copy(&legacy, dir.join("removed.txt"));
        }
        let log = fs::OpenOptions::new().create(true).append(true).open(dir.join("removed.txt")).map_err(|e| e.to_string())?;
        Ok((Runner { log, failed: 0 }, dir))
    }

    fn did(&mut self, what: String, ok: bool) {
        println!("{}  {what}", if ok { t!("удалено", "removed", ja: "削除しました", pt: "removido", zh: "已移除", es: "quitado", de: "entfernt", fr: "supprimé", tr: "kaldırıldı", tw: "已移除", uk: "видалено") } else { t!("ОШИБКА ", "FAILED ", ja: "失敗   ", pt: "FALHOU ", zh: "失败   ", es: "FALLÓ", de: "FEHLER ", fr: "ÉCHEC ", tr: "BAŞARISIZ ", tw: "失敗   ", uk: "ПОМИЛКА ") });
        if ok {
            let _ = writeln!(self.log, "{what}");
            let _ = self.log.flush();
        } else {
            self.failed += 1;
        }
        flush_out();
    }

    fn finish(self, dir: &PathBuf, admin: bool) -> Result<(), String> {
        let failed = self.failed;
        println!("{}", tf!("\nОтменить это нельзя. Журнал удалённого: {}", "\nThis cannot be undone. A log of what was removed: {}", ja: "\nこの操作は元に戻せません。削除したもののログ: {}", pt: "\nIsto não pode ser desfeito. Registro do que foi removido: {}", zh: "\n此操作无法撤销。已移除内容的日志：{}", es: "\nEsto no se puede deshacer. Registro de lo que se quitó: {}", de: "\nDas lässt sich nicht rückgängig machen. Protokoll der entfernten Elemente: {}", fr: "\nCette opération est irréversible. Journal des éléments supprimés : {}", tr: "\nBu işlem geri alınamaz. Kaldırılanların günlüğü: {}", tw: "\n此操作無法復原。已移除項目的記錄檔：{}", uk: "\nСкасувати це не можна. Журнал видаленого: {}", dir.join("removed.txt").display()));
        if failed > 0 {
            if admin { Err(tf!("не удалось выполнить: {} (нужны права администратора)", "{} item(s) failed (run as administrator)", ja: "{} 件失敗しました (管理者として実行してください)", pt: "{} item(ns) falharam (execute como administrador)", zh: "{} 项失败（请以管理员身份运行）", es: "fallaron {} elemento(s) (ejecuta como administrador)", de: "{} Element(e) fehlgeschlagen (als Administrator ausführen)", fr: "{} élément(s) en échec (exécutez en tant qu’administrateur)", tr: "{} öğe başarısız (yönetici olarak aç)", tw: "{} 個項目失敗（請以系統管理員身分執行）", uk: "не вдалося виконати: {} (потрібні права адміністратора)", failed)) } else { Err(tf!("не удалось выполнить: {}", "{} item(s) failed", ja: "{} 件失敗しました", pt: "{} item(ns) falharam", zh: "{} 项失败", es: "fallaron {} elemento(s)", de: "{} Element(e) fehlgeschlagen", fr: "{} élément(s) en échec", tr: "{} öğe başarısız", tw: "{} 個項目失敗", ko: "{}개 항목 실패", uk: "не вдалося виконати: {}", failed)) }
        } else {
            Ok(())
        }
    }
}

/// A package's identity for the read-back: kind + full package name.
fn identity(i: &Item) -> String {
    match i {
        Item::Appx { full, .. } => format!("appx|{full}"),
        Item::Prov { pkg, .. } => format!("prov|{pkg}"),
    }
}

/// Which of the removed packages are still listed afterwards (pure).
pub(crate) fn still_present(removed: &[String], listed: &[Item]) -> Vec<String> {
    let now: Vec<String> = listed.iter().map(identity).collect();
    removed.iter().filter(|id| now.iter().any(|n| n.eq_ignore_ascii_case(id))).cloned().collect()
}

fn remove_items(runner: &mut Runner, items: Vec<Item>, admin: bool) {
    // Remove first, report after the read-back: a Remove-* exit code alone
    // used to print "removed" for packages still installed afterwards.
    let mut done: Vec<(String, String, bool)> = vec![]; // label, identity, claimed ok
    for i in &items {
        let (label, ok) = match i {
            // unelevated: only the current user's package, no -AllUsers
            Item::Appx { full, name } => (tf!("приложение {name}", "app {name}", ja: "アプリ {name}", pt: "app {name}", zh: "应用 {name}", es: "aplicación {name}", de: "App {name}", fr: "application {name}", tr: "uygulama {name}", tw: "應用程式 {name}", uk: "програма {name}"), ps(&format!("Remove-AppxPackage -Package '{full}'{} -ErrorAction Stop", if admin { " -AllUsers" } else { "" }), 180).0),
            Item::Prov { pkg, name } => (tf!("подготовлено {name}", "provisioned {name}", ja: "プロビジョニング {name}", pt: "provisionado {name}", zh: "预置应用 {name}", es: "en imagen {name}", de: "bereitgestellt {name}", fr: "application préinstallée {name}", tr: "ön yüklü {name}", tw: "預載應用程式 {name}", uk: "підготовлено {name}"), ps(&format!("Remove-AppxProvisionedPackage -Online -PackageName '{pkg}' -ErrorAction Stop"), 180).0),
        };
        done.push((label, identity(i), ok));
    }
    if done.is_empty() {
        return;
    }
    match found(admin) {
        Ok(listed) => {
            let ids: Vec<String> = done.iter().map(|d| d.1.clone()).collect();
            let still = still_present(&ids, &listed);
            for (label, id, ok) in done {
                let gone = !still.iter().any(|x| x.eq_ignore_ascii_case(&id));
                if ok && !gone {
                    runner.did(tf!("{label}：卸载命令说成功，但复查包还在", "{label}: the removal claimed success but the package is still there on re-check", zh: "{label}：卸载命令说成功，但复查包还在", tw: "{label}：解除安裝命令說成功，但複查套件還在", uk: "{label}: видалення заявило успіх, але пакет досі на місці при повторній перевірці"), false);
                } else {
                    runner.did(label, ok && gone);
                }
            }
        }
        Err(e) => {
            // cannot re-list: unverified is not removed
            for (label, _, _) in done {
                runner.did(tf!("{label}：无法复查是否已卸载（{e}）", "{label}: could not re-check whether it is gone ({e})", zh: "{label}：无法复查是否已卸载（{e}）", tw: "{label}：無法複查是否已解除安裝（{e}）", uk: "{label}: не вдалося перевірити, чи видалено ({e})"), false);
            }
        }
    }
}

fn remove_tasks(runner: &mut Runner, tasks: &[&str]) {
    for t in tasks {
        let ok = run("schtasks.exe", &["/Delete", "/TN", t, "/F"], 30).0;
        // read back: the task must really be gone, not just claimed deleted
        runner.did(tf!("задача {t}", "task {t}", ja: "タスク {t}", pt: "tarefa {t}", zh: "任务 {t}", es: "tarea {t}", de: "Aufgabe {t}", fr: "tâche {t}", tr: "görev {t}", tw: "排程工作 {t}", uk: "завдання {t}"), ok && !task_exists(t));
    }
}

fn remove_onedrive(runner: &mut Runner, setup: Option<PathBuf>) {
    let _ = run("taskkill", &["/f", "/im", "OneDrive.exe"], 15);
    match setup {
        Some(p) => {
            let ok = run(&p.display().to_string(), &["/uninstall"], 300).0;
            runner.did("OneDrive".into(), ok && onedrive_setup().is_none()); // read back: setup gone
        }
        None => println!("{}", t!("пропуск  OneDrive: не найден", "skip     OneDrive: not present", ja: "スキップ OneDrive: 見つかりません", pt: "pular    OneDrive: não encontrado", zh: "跳过     OneDrive：未安装", es: "omite    OneDrive: no existe", de: "überspr. OneDrive: nicht vorhanden", fr: "ignoré     OneDrive : absent", tr: "atla     OneDrive: mevcut değil", tw: "略過     OneDrive：未安裝", uk: "пропуск  OneDrive: не знайдено")),
    }
    flush_out();
}

fn remove_edge(runner: &mut Runner, setup: Option<PathBuf>) {
    match setup {
        // Windows only lets Edge go outside the EU when this value exists
        Some(p) => {
            let _ = run("reg", &["add", r"HKLM\SOFTWARE\Microsoft\EdgeUpdateDev", "/v", "AllowUninstall", "/t", "REG_SZ", "/d", "", "/f"], 15);
            let ok = run(&p.display().to_string(), &["--uninstall", "--system-level", "--verbose-logging", "--force-uninstall"], 300).0;
            runner.did(t!("Edge (по возможности, Windows может отказать)", "Edge (best effort, Windows may refuse)", ja: "Edge (可能な範囲で。Windows が拒否することがあります)", pt: "Edge (melhor esforço, o Windows pode recusar)", zh: "Edge（尽力而为，Windows 可能会拒绝）", es: "Edge (con lo que se pueda, Windows puede negarse)", de: "Edge (nach Möglichkeit, Windows kann es verweigern)", fr: "Edge (dans la mesure du possible, Windows peut refuser)", tr: "Edge (mümkünse kaldırılır, Windows reddedebilir)", tw: "Edge（盡力嘗試，Windows 可能會拒絕）", uk: "Edge (за можливості, Windows може відмовити)").into(), ok && edge_setup().is_none()) // read back: no Edge setup left
        }
        None => println!("{}", t!("пропуск  Edge: не найден", "skip     Edge: not present", ja: "スキップ Edge: 見つかりません", pt: "pular    Edge: não encontrado", zh: "跳过     Edge：未安装", es: "omite    Edge: no existe", de: "überspr. Edge: nicht vorhanden", fr: "ignoré     Edge : absent", tr: "atla     Edge: mevcut değil", tw: "略過     Edge：未安裝", uk: "пропуск  Edge: не знайдено")),
    }
    flush_out();
}

/// The system part only (provisioned/all-users apps, telemetry tasks,
/// system-level Edge): the elevated re-run, or the tail of an elevated run.
/// It never rescans the current user's apps as a separate step: `-AllUsers`
/// here removes what the per-user pass could not (other users, refusals).
fn apply_system_part(runner: &mut Runner, edge: bool) -> Result<(), String> {
    // enumeration and setup search in the background, removal in foreground
    let tasks_thread = std::thread::spawn(|| TELEMETRY_TASKS.iter().filter(|t| task_exists(t)).copied().collect::<Vec<_>>());
    let edge_thread = edge.then(|| std::thread::spawn(edge_setup));
    let items = found(true)?;
    remove_items(runner, items, true);
    let tasks = tasks_thread.join().unwrap_or_default();
    remove_tasks(runner, &tasks);
    if edge {
        remove_edge(runner, edge_thread.and_then(|h| h.join().ok()).flatten());
    }
    Ok(())
}

/// The elevated re-run: system part only, same log.
pub(crate) fn apply_system(edge: bool) -> Result<(), String> {
    if !winrust_common::proc::elevated() {
        return Err(t!("системная часть требует прав администратора", "the system part needs administrator rights", ja: "システム部分には管理者権限が必要です", pt: "a parte de sistema precisa de direitos de administrador", zh: "系统部分需要管理员权限", es: "la parte de sistema necesita derechos de administrador", de: "der Systemteil braucht Administratorrechte", fr: "la partie système demande des droits d’administrateur", tr: "sistem kısmı yönetici hakları ister", tw: "系統部分需要系統管理員權限", ko: "시스템 부분에는 관리자 권한이 필요합니다", uk: "системна частина потребує прав адміністратора").into());
    }
    let (mut runner, dir) = Runner::open()?;
    apply_system_part(&mut runner, edge)?;
    runner.finish(&dir, true)
}

pub(crate) fn apply(od: bool, edge: bool) -> Result<(), String> {
    let admin = winrust_common::proc::elevated();
    if admin {
        // already elevated: everything in this process, as the original
        let (mut runner, dir) = Runner::open()?;
        let od_thread = od.then(|| std::thread::spawn(onedrive_setup));
        apply_system_part(&mut runner, edge)?;
        if od {
            remove_onedrive(&mut runner, od_thread.and_then(|h| h.join().ok()).flatten());
        }
        return runner.finish(&dir, true);
    }
    // Standard user: per-user items first with no prompt (current user's apps
    // and OneDrive), each reported as it finishes; then one administrator
    // confirmation for the system part, re-running this exe elevated.
    note_unelevated();
    let (mut runner, dir) = Runner::open()?;
    let od_thread = od.then(|| std::thread::spawn(onedrive_setup));
    let items = found(false)?;
    remove_items(&mut runner, items, false);
    if od {
        remove_onedrive(&mut runner, od_thread.and_then(|h| h.join().ok()).flatten());
    }
    let user_failed = runner.failed;
    let _ = runner.finish(&dir, false); // log line; failures counted above, system part still runs
    let mut args = vec!["--apply-system".to_string()];
    if edge {
        args.push("--edge".into());
    }
    match elevate::run_elevated(&args) {
        Ok(0) if user_failed == 0 => Ok(()),
        Ok(0) => Err(tf!("обычные пункты: не удалось выполнить: {user_failed}; системная часть выполнена", "per-user items: {user_failed} item(s) failed; the system part is done", ja: "ユーザー項目: {user_failed} 件失敗。システム部分は完了", pt: "itens do usuário: {user_failed} item(ns) falharam; a parte de sistema está pronta", zh: "普通项：{user_failed} 项失败；系统部分已完成", es: "elementos del usuario: fallaron {user_failed} elemento(s); la parte de sistema está hecha", de: "Benutzereinträge: {user_failed} Element(e) fehlgeschlagen; der Systemteil ist erledigt", fr: "éléments utilisateur : {user_failed} élément(s) en échec ; la partie système est faite", tr: "kullanıcı öğeleri: {user_failed} öğe başarısız; sistem kısmı tamamlandı", tw: "普通項目：{user_failed} 項失敗；系統部分已完成", ko: "사용자 항목: {user_failed}개 항목 실패. 시스템 부분은 완료", uk: "користувацькі пункти: не вдалося виконати: {user_failed}; системну частину виконано")),
        Ok(code) => Err(tf!("системная часть завершилась с ошибкой (код {code}); обычные пункты уже выполнены, системные — частично или нет, см. вывод выше", "the system part finished with an error (code {code}); per-user items are done, system items partly or not at all, see the output above", ja: "システム部分がエラーで終了しました (コード {code})。ユーザー項目は完了、システム項目は一部または未完了です。上記の出力を参照してください", pt: "a parte de sistema terminou com erro (código {code}); itens do usuário feitos, itens de sistema em parte ou não, veja a saída acima", zh: "系统部分以错误结束（代码 {code}）；普通项已完成，系统项部分完成或未完成，见上方输出", es: "la parte de sistema terminó con error (código {code}); elementos del usuario hechos, elementos de sistema en parte o nada, ver la salida de arriba", de: "der Systemteil endete mit einem Fehler (Code {code}); Benutzereinträge sind erledigt, Systemeinträge teilweise oder gar nicht, siehe Ausgabe oben", fr: "la partie système s’est terminée en erreur (code {code}) ; éléments utilisateur faits, éléments système en partie ou pas du tout, voir la sortie ci-dessus", tr: "sistem kısmı hatayla bitti (kod {code}); kullanıcı öğeleri tamam, sistem öğeleri kısmen veya hiç, yukarıdaki çıktıya bakın", tw: "系統部分以錯誤結束（代碼 {code}）；普通項目已完成，系統項目部分完成或未完成，見上方輸出", ko: "시스템 부분이 오류로 끝났습니다(코드 {code}). 사용자 항목은 완료, 시스템 항목은 일부 또는 미완료입니다. 위 출력을 참조하세요", uk: "системна частина завершилася з помилкою (код {code}); користувацькі пункти виконано, системні — частково або ні, див. вивід вище")),
        Err(elevate::ElevateError::Cancelled) => Err(t!("подтверждение администратора отменено: обычные пункты выполнены, системные пункты не выполнены", "administrator confirmation was cancelled: per-user items are done, system items were not done", ja: "管理者確認がキャンセルされました: ユーザー項目は完了、システム項目は未実行です", pt: "a confirmação de administrador foi cancelada: itens do usuário feitos, itens de sistema não foram feitos", zh: "管理员确认已取消：普通项已完成，系统项未执行", es: "la confirmación de administrador se canceló: elementos del usuario hechos, elementos de sistema no se hicieron", de: "die Administratorbestätigung wurde abgebrochen: Benutzereinträge erledigt, Systemeinträge wurden nicht ausgeführt", fr: "la confirmation d’administrateur a été annulée : éléments utilisateur faits, éléments système non faits", tr: "yönetici onayı iptal edildi: kullanıcı öğeleri tamam, sistem öğeleri yapılmadı", tw: "系統管理員確認已取消：普通項目已完成，系統項目未執行", ko: "관리자 확인이 취소되었습니다. 사용자 항목은 완료, 시스템 항목은 수행되지 않았습니다", uk: "підтвердження адміністратора скасовано: користувацькі пункти виконано, системні пункти не виконано").into()),
        Err(elevate::ElevateError::Failed(e)) => Err(tf!("не удалось запустить системную часть от администратора: {e}; системные пункты не выполнены", "could not start the system part as administrator: {e}; system items were not done", ja: "システム部分を管理者として開始できませんでした: {e}。システム項目は未実行です", pt: "não foi possível iniciar a parte de sistema como administrador: {e}; itens de sistema não foram feitos", zh: "无法以管理员身份启动系统部分：{e}；系统项未执行", es: "no se pudo iniciar la parte de sistema como administrador: {e}; elementos de sistema no se hicieron", de: "der Systemteil konnte nicht als Administrator gestartet werden: {e}; Systemeinträge wurden nicht ausgeführt", fr: "impossible de démarrer la partie système en tant qu’administrateur : {e} ; éléments système non faits", tr: "sistem kısmı yönetici olarak başlatılamadı: {e}; sistem öğeleri yapılmadı", tw: "無法以系統管理員身分啟動系統部分：{e}；系統項目未執行", ko: "시스템 부분을 관리자로 시작할 수 없습니다: {e}. 시스템 항목은 수행되지 않았습니다", uk: "не вдалося запустити системну частину від адміністратора: {e}; системні пункти не виконано")),
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_still_listed_after_removal_is_not_gone() {
        let removed = vec!["appx|Microsoft.BingNews_1_x64__x".to_string(), "prov|Clipchamp_1".to_string()];
        let listed = vec![Item::Appx { full: "microsoft.bingnews_1_x64__x".into(), name: "Microsoft.BingNews".into() }];
        assert_eq!(still_present(&removed, &listed), ["appx|Microsoft.BingNews_1_x64__x"]);
        assert!(still_present(&removed, &[]).is_empty());
    }
}
