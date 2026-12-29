use crate::catalog::Group;
use crate::elevate::{ElevateError, run_elevated};
use crate::probe::{elevated, journal_present, system_undo_path, user_undo_path};
pub(crate) use crate::restore::{UndoEntry, entry_is_system, parse_undo_line, restore_entry, restore_user_entry};
#[cfg(test)]
pub(crate) use crate::restore::{known, restore_defender_exclusion, task_is_missing};
use std::{fs, io, path::Path};
use winrust_common::{t, tf};

/// The left-margin marker of an undo line: eight columns in every language.
fn restored(ok: bool) -> &'static str {
    if ok {
        t!("восстановлено", "restored", ja: "復元    ", pt: "restaurado", zh: "已恢复  ", es: "restaurado", de: "wiederhergestellt", fr: "restauré", tr: "geri yüklendi", tw: "已還原", uk: "відновлено")
    } else {
        t!("ОШИБКА  ", "FAILED  ", ja: "失敗    ", pt: "FALHOU   ", zh: "失败    ", es: "FALLÓ", de: "FEHLER  ", fr: "ÉCHEC  ", tr: "BAŞARISIZ  ", tw: "失敗    ", uk: "ПОМИЛКА  ")
    }
}

pub(crate) fn undo_journal(path: &Path, read: io::Result<String>, mut restore: impl FnMut(UndoEntry<'_>) -> bool) -> Result<(), String> {
    let text = match read {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            println!("{}", t!("отменять нечего (нет файла отмены)", "nothing to undo (no undo file)", ja: "元に戻すものはありません (元に戻すファイルがありません)", pt: "nada para desfazer (sem arquivo de desfazer)", zh: "没有可撤销的内容（没有撤销文件）", es: "nada que deshacer (no hay archivo para deshacer)", de: "nichts rückgängig zu machen (keine Rückgängig-Datei)", fr: "rien à annuler (aucun fichier d’annulation)", tr: "geri alınacak bir şey yok (geri alma dosyası yok)", tw: "沒有可還原的項目（找不到還原檔案）", uk: "скасовувати нічого (немає файлу скасування)"));
            return Ok(());
        }
        Err(error) => return Err(tf!("Не удалось прочитать файл отмены {}: {error}", "Could not read undo file {}: {error}", ja: "元に戻すファイル {} を読み取れませんでした: {error}", pt: "Não foi possível ler o arquivo de desfazer {}: {error}", zh: "无法读取撤销文件 {}：{error}", es: "No se pudo leer el archivo para deshacer {}: {error}", de: "Rückgängig-Datei {} konnte nicht gelesen werden: {error}", fr: "Impossible de lire le fichier d’annulation {} : {error}", tr: "{} geri alma dosyası okunamadı: {error}", tw: "無法讀取還原檔案 {}：{error}", uk: "Не вдалося прочитати файл скасування {}: {error}", path.display())),
    };
    let invalid = |line| tf!("Неверная строка {line} в файле отмены {}; файл сохранён", "Invalid line {line} in undo file {}; the file was kept", ja: "元に戻すファイル {} の {line} 行目が無効です。ファイルは保持されました", pt: "Linha {line} inválida no arquivo de desfazer {}; o arquivo foi mantido", zh: "撤销文件 {} 的第 {line} 行无效，文件已保留", es: "Línea {line} no válida en el archivo para deshacer {}; el archivo se conservó", de: "Ungültige Zeile {line} in der Rückgängig-Datei {}; die Datei wurde beibehalten", fr: "Ligne {line} invalide dans le fichier d’annulation {} ; le fichier a été conservé", tr: "Geri alma dosyasında geçersiz satır {line}: {}; dosya korundu", tw: "還原檔案 {} 的第 {line} 行無效；檔案已保留", uk: "Неправильний рядок {line} у файлі скасування {}; файл збережено", path.display());
    let entries: Vec<_> = text.lines().enumerate().map(|(index, line)| {
        parse_undo_line(line).map(|entry| (line, entry)).ok_or_else(|| invalid(index + 1))
    }).collect::<Result<_, _>>()?;
    // The writer terminates each record before applying its change. A torn final record can still look valid.
    if !text.is_empty() && !text.ends_with('\n') {
        return Err(invalid(entries.len()));
    }

    let mut failed = 0;
    // The first entry for each item holds the original value, so play later entries back first.
    for (line, entry) in entries.into_iter().rev() {
        let ok = restore(entry);
        failed += !ok as u32;
        println!("{}", tf!("{0}  {1}", "{0}  {1}", ja: "{0}  {1}", pt: "{0}  {1}", zh: "{0}  {1}", es: "{0}  {1}", tw: "{0}  {1}", uk: "{0}  {1}", restored(ok), line));
    }
    if failed > 0 {
        return Err(tf!("{failed} элемент(ов) не восстановлено; файл отмены сохранён в {}", "{failed} item(s) not restored; the undo file is kept at {}", ja: "{failed} 件を元に戻せませんでした。元に戻すファイルは {} に残っています", pt: "{failed} item(ns) não restaurado(s); o arquivo de desfazer foi mantido em {}", zh: "{failed} 项未能恢复；撤销文件保留在 {}", es: "{failed} elemento(s) sin restaurar; el archivo para deshacer se conserva en {}", de: "{failed} Element(e) nicht wiederhergestellt; die Rückgängig-Datei bleibt unter {} erhalten", fr: "{failed} élément(s) non restauré(s) ; le fichier d’annulation est conservé dans {}", tr: "{failed} öğe geri yüklenemedi; geri alma dosyası burada: {}", tw: "{failed} 個項目未能還原；還原檔案已保留於 {}", uk: "{failed} ел. не відновлено; файл скасування збережено в {}", path.display()));
    }
    fs::remove_file(path).map_err(|e| e.to_string())?;
    println!("{}", t!("\nВсё восстановлено (службы снова запустятся после перезагрузки или вручную).", "\nRestored (services start again after a reboot or by hand).", ja: "\n復元しました (サービスは再起動後、または手動で再び開始されます)。", pt: "\nRestaurado (os serviços voltam a iniciar após reiniciar ou manualmente).", zh: "\n已恢复（服务会在重启后或手动启动时重新运行）。", es: "\nRestaurado (los servicios vuelven a iniciarse tras reiniciar o a mano).", de: "\nWiederhergestellt (Dienste starten nach einem Neustart oder von Hand wieder).", fr: "\nRestauré (les services redémarreront après un redémarrage ou manuellement).", tr: "\nGeri yüklendi (hizmetler yeniden başlatınca veya elle çalışır).", tw: "\n已全部還原（服務將在重新啟動或手動啟動後再次執行）。", uk: "\nУсе відновлено (служби знову запустяться після перезавантаження або вручну)."));
    Ok(())
}

/// Undoes one group in this process; `true` when a system journal is
/// waiting for the one administrator confirmation (unelevated only).
fn undo_one(g: Group) -> Result<bool, String> {
    let user = user_undo_path(g);
    let system = system_undo_path(g);
    let user_present = user.as_deref().is_some_and(journal_present);
    let system_present = journal_present(&system);
    if !user_present && !system_present {
        // the old "nothing to undo" answer, against whichever path we have
        let path = user.unwrap_or(system);
        return undo_journal(&path, fs::read_to_string(&path), restore_entry).map(|()| false);
    }
    let mut first_err: Option<String> = None;
    // Per-user journal first: a legacy protected journal holds the older
    // originals, so it is replayed last and wins where both name one value.
    if user_present {
        let path = user.as_deref().unwrap();
        if fs::read_to_string(path).is_ok_and(|text| {
            text.lines().filter_map(parse_undo_line).any(|e| entry_is_system(&e))
        }) {
            println!("{}", t!("системные записи в пользовательском файле отмены не воспроизводятся: они должны лежать в защищённом файле администратора и будут показаны как ошибки", "system entries in the per-user undo file are not replayed: they belong in the administrator-protected undo file and will show as failed", ja: "ユーザー用取り消しファイル内のシステム項目は再生されません。管理者保護の取り消しファイルにあるべきもので、失敗として表示されます", pt: "entradas de sistema no arquivo de desfazer do usuário não são reproduzidas: elas pertencem ao arquivo protegido do administrador e aparecerão como falha", zh: "用户撤销文件中的系统项不会被回放：它们应位于管理员保护的撤销文件中，并会显示为失败", es: "las entradas de sistema del archivo de deshacer del usuario no se reproducen: pertenecen al archivo protegido del administrador y se mostrarán como fallidas", de: "Systemeinträge in der benutzereigenen Rückgängig-Datei werden nicht wiedergegeben: Sie gehören in die administratorgeschützte Datei und erscheinen als fehlgeschlagen", fr: "les entrées système du fichier d’annulation de l’utilisateur ne sont pas rejouées : elles appartiennent au fichier protégé de l’administrateur et s’afficheront en échec", tr: "kullanıcı geri alma dosyasındaki sistem girdileri yeniden oynatılmaz: yönetici korumalı dosyaya aittirler ve başarısız görünürler", tw: "使用者還原檔案中的系統項目不會被重播：它們應位於系統管理員保護的還原檔案中，並會顯示為失敗", ko: "사용자 실행 취소 파일의 시스템 항목은 재생되지 않습니다. 관리자 보호 파일에 속하며 실패로 표시됩니다", uk: "системні записи у файлі скасування користувача не відтворюються: вони мають бути в захищеному файлі адміністратора і покажуться як помилки"));
        }
        if let Err(e) = undo_journal(path, fs::read_to_string(path), restore_user_entry) {
            first_err.get_or_insert(e);
        }
    }
    let mut system_waiting = false;
    if system_present {
        if elevated() {
            if let Err(e) = undo_journal(&system, fs::read_to_string(&system), restore_entry) {
                first_err.get_or_insert(e);
            }
        } else {
            // Not dropped and not faked: the caller asks once for administrator
            // confirmation and the elevated re-run replays this journal.
            system_waiting = true;
        }
    }
    first_err.map_or(Ok(system_waiting), Err)
}


/// Undoes the groups: per-user journals in this process, then — only if a
/// system journal is actually waiting — one administrator confirmation for
/// all of them together. Nothing waiting, no prompt.
pub(crate) fn undo_many(groups: &[Group]) -> Result<(), String> {
    let mut waiting: Vec<Group> = vec![];
    let mut first_err: Option<String> = None;
    for &g in groups {
        match undo_one(g) {
            Ok(true) => waiting.push(g),
            Ok(false) => {}
            Err(e) => { first_err.get_or_insert(e); }
        }
    }
    if !waiting.is_empty() {
        let mut args = vec!["--undo-system".to_string()];
        args.extend(waiting.iter().map(|g| g.name().to_string()));
        let result = match run_elevated(&args) {
            Ok(0) => Ok(()),
            Ok(code) => Err(tf!("отмена системной части завершилась с ошибкой (код {code}); обычные пункты уже возвращены, системные — частично или нет, см. вывод выше", "undoing the system part finished with an error (code {code}); per-user items are restored, system items partly or not at all, see the output above", ja: "システム部分の取り消しがエラーで終了しました (コード {code})。ユーザー項目は復元済み、システム項目は一部または未復元です。上記の出力を参照してください", pt: "desfazer a parte de sistema terminou com erro (código {code}); itens do usuário restaurados, itens de sistema em parte ou não, veja a saída acima", zh: "撤销系统部分以错误结束（代码 {code}）；普通项已恢复，系统项部分恢复或未恢复，见上方输出", es: "deshacer la parte de sistema terminó con error (código {code}); elementos del usuario restaurados, elementos de sistema en parte o nada, ver la salida de arriba", de: "das Rückgängigmachen des Systemteils endete mit einem Fehler (Code {code}); Benutzereinträge sind wiederhergestellt, Systemeinträge teilweise oder gar nicht, siehe Ausgabe oben", fr: "l’annulation de la partie système s’est terminée en erreur (code {code}) ; éléments utilisateur restaurés, éléments système en partie ou pas du tout, voir la sortie ci-dessus", tr: "sistem kısmını geri alma hatayla bitti (kod {code}); kullanıcı öğeleri geri yüklendi, sistem öğeleri kısmen veya hiç, yukarıdaki çıktıya bakın", tw: "還原系統部分以錯誤結束（代碼 {code}）；普通項目已還原，系統項目部分還原或未還原，見上方輸出", ko: "시스템 부분 실행 취소가 오류로 끝났습니다(코드 {code}). 사용자 항목은 복원, 시스템 항목은 일부 또는 미복원입니다. 위 출력을 참조하세요", uk: "скасування системної частини завершилося з помилкою (код {code}); користувацькі пункти відновлено, системні — частково або ні, див. вивід вище")),
            Err(ElevateError::Cancelled) => Err(t!("подтверждение администратора отменено: обычные пункты возвращены, системные пункты не возвращены", "administrator confirmation was cancelled: per-user items are restored, system items were not restored", ja: "管理者確認がキャンセルされました: ユーザー項目は復元済み、システム項目は未復元です", pt: "a confirmação de administrador foi cancelada: itens do usuário restaurados, itens de sistema não foram restaurados", zh: "管理员确认已取消：普通项已恢复，系统项未恢复", es: "la confirmación de administrador se canceló: elementos del usuario restaurados, elementos de sistema no se restauraron", de: "die Administratorbestätigung wurde abgebrochen: Benutzereinträge wiederhergestellt, Systemeinträge wurden nicht wiederhergestellt", fr: "la confirmation d’administrateur a été annulée : éléments utilisateur restaurés, éléments système non restaurés", tr: "yönetici onayı iptal edildi: kullanıcı öğeleri geri yüklendi, sistem öğeleri geri yüklenmedi", tw: "系統管理員確認已取消：普通項目已還原，系統項目未還原", ko: "관리자 확인이 취소되었습니다. 사용자 항목은 복원, 시스템 항목은 복원되지 않았습니다", uk: "підтвердження адміністратора скасовано: користувацькі пункти відновлено, системні пункти не відновлено").into()),
            Err(ElevateError::Failed(e)) => Err(tf!("не удалось запустить отмену системной части от администратора: {e}; системные пункты не возвращены", "could not start undoing the system part as administrator: {e}; system items were not restored", ja: "システム部分の取り消しを管理者として開始できませんでした: {e}。システム項目は未復元です", pt: "não foi possível iniciar desfazer a parte de sistema como administrador: {e}; itens de sistema não foram restaurados", zh: "无法以管理员身份启动撤销系统部分：{e}；系统项未恢复", es: "no se pudo iniciar deshacer la parte de sistema como administrador: {e}; elementos de sistema no se restauraron", de: "das Rückgängigmachen des Systemteils konnte nicht als Administrator gestartet werden: {e}; Systemeinträge wurden nicht wiederhergestellt", fr: "impossible de démarrer l’annulation de la partie système en tant qu’administrateur : {e} ; éléments système non restaurés", tr: "sistem kısmını geri alma yönetici olarak başlatılamadı: {e}; sistem öğeleri geri yüklenmedi", tw: "無法以系統管理員身分啟動還原系統部分：{e}；系統項目未還原", ko: "시스템 부분 실행 취소를 관리자로 시작할 수 없습니다: {e}. 시스템 항목은 복원되지 않았습니다", uk: "не вдалося запустити скасування системної частини від адміністратора: {e}; системні пункти не відновлено")),
        };
        if let Err(e) = result {
            first_err.get_or_insert(e);
        }
    }
    first_err.map_or(Ok(()), Err)
}

/// The elevated re-run: system journals of the groups only, replayed through
/// the same allowlist (`known`) as any undo. The per-user journal is never
/// read here, so user-writable lines cannot drive system values back in.
pub(crate) fn undo_system(groups: &[Group]) -> Result<(), String> {
    if !elevated() {
        return Err(t!("системная часть требует прав администратора", "the system part needs administrator rights", ja: "システム部分には管理者権限が必要です", pt: "a parte de sistema precisa de direitos de administrador", zh: "系统部分需要管理员权限", es: "la parte de sistema necesita derechos de administrador", de: "der Systemteil braucht Administratorrechte", fr: "la partie système demande des droits d’administrateur", tr: "sistem kısmı yönetici hakları ister", tw: "系統部分需要系統管理員權限", ko: "시스템 부분에는 관리자 권한이 필요합니다", uk: "системна частина потребує прав адміністратора").into());
    }
    let mut first_err: Option<String> = None;
    for &g in groups {
        let system = system_undo_path(g);
        if journal_present(&system) {
            if let Err(e) = undo_journal(&system, fs::read_to_string(&system), restore_entry) {
                first_err.get_or_insert(e);
            }
        }
    }
    first_err.map_or(Ok(()), Err)
}
