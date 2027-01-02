//! Applying a WinRust update the notification offered (`winrust-update://apply/<ver>`, handled in main).
//! There is no WinRust Updates page in Settings any more; this is only the protocol entry the toast
//! points at, so the update mechanism itself keeps working. Progress and the result go to the bottom bar.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ElevatedErr {
    Missing,
    Canceled,
    Blocked,
    Failed,
    TimedOut,
}

/// Runs `exe` with `args_str` silently elevated (`runas` + `SW_HIDE`), distinguishing user cancel vs antivirus/missing exe.
fn run_elevated_hidden(exe: &std::path::Path, args_str: &str) -> Result<u32, ElevatedErr> {
    use windows_sys::Win32::{
        Foundation::{GetLastError, WAIT_OBJECT_0},
        System::Threading::{GetExitCodeProcess, WaitForSingleObject},
        UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
    };
    if !exe.is_file() {
        return Err(ElevatedErr::Missing);
    }
    let verb = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let args = wide(args_str);
    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = SEE_MASK_NOCLOSEPROCESS;
    sei.lpVerb = verb.as_ptr();
    sei.lpFile = file.as_ptr();
    sei.lpParameters = args.as_ptr();
    sei.nShow = SW_HIDE;
    if unsafe { ShellExecuteExW(&mut sei) } == 0 || sei.hProcess.is_null() {
        let err = unsafe { GetLastError() };
        return Err(match err {
            1223 => ElevatedErr::Canceled, // ERROR_CANCELLED
            225 | 226 => ElevatedErr::Blocked, // ERROR_VIRUS_INFECTED | ERROR_VIRUS_DELETED
            2 | 3 => ElevatedErr::Missing, // ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND
            _ => ElevatedErr::Failed,
        });
    }
    let mut code = 1u32;
    unsafe {
        // an update apply may take minutes; fifteen is the hang line (the elevated
        // child is left running on timeout: an unelevated caller cannot kill it)
        let waited = WaitForSingleObject(sei.hProcess, 900_000);
        let read = if waited == WAIT_OBJECT_0 { GetExitCodeProcess(sei.hProcess, &mut code) } else { 0 };
        CloseHandle(sei.hProcess);
        if waited != WAIT_OBJECT_0 { Err(ElevatedErr::TimedOut) } else if read != 0 { Ok(code) } else { Err(ElevatedErr::Failed) }
    }
}


fn approved_apply_args(version: &str) -> Option<String> {
    winrust_common::install::parse_ver(version).map(|_| format!("autoupdate approved {version}"))
}

static APPLYING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Applies the offered update silently in place (never opens the `WinRust Updater.exe` GUI).
pub(crate) fn run_winrust_apply(version: String) {
    let Some(args) = approved_apply_args(&version) else { return };
    if APPLYING.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return; // one at a time
    }
    note(tf!("Обновление WinRust до {version}…", "Updating WinRust to {version}…", ja: "WinRust を {version} に更新中…", pt: "Atualizando o WinRust para {version}…", zh: "正在将 WinRust 更新到 {version}…", es: "Actualizando WinRust a {version}…", de: "WinRust wird auf {version} aktualisiert…", fr: "Mise à jour de WinRust vers {version}…", tr: "WinRust {version} sürümüne güncelleniyor…", tw: "正在將 WinRust 更新至 {version}…", ko: "WinRust를 {version}(으)로 업데이트 중…", uk: "Оновлення WinRust до {version}…"));
    std::thread::spawn(move || {
        let started_at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let self_exe = winrust_common::install::self_exe();
        let upd_exe = winrust_common::install::updater_exe();
        let primary = if self_exe.is_file() { self_exe.clone() } else { upd_exe.clone() };
        let mut code = run_elevated_hidden(&primary, &args);
        let mut used_legacy = false;
        // Legacy v0.8.6/v0.8.7/v0.8.8 WinRust.exe exits with code 2 on `autoupdate approved`: fall back silently.
        if code == Ok(2) {
            if upd_exe.is_file() && upd_exe != primary {
                code = run_elevated_hidden(&upd_exe, &args);
            } else if self_exe.is_file() {
                used_legacy = true;
                code = run_elevated_hidden(&self_exe, "autoupdate");
                if code == Ok(0) {
                    code = run_elevated_hidden(&self_exe, "autoupdate");
                }
            }
        }
        APPLYING.store(false, std::sync::atomic::Ordering::Relaxed);
        let now_ver = winrust_common::install::installed_version().unwrap_or_default();
        let reached = winrust_common::install::parse_ver(&now_ver).zip(winrust_common::install::parse_ver(&version)).is_some_and(|(cur, tgt)| cur >= tgt);
        let msg: String = match code {
            Ok(0) if reached => t!("Обновление завершено", "Update complete", ja: "更新が完了しました", pt: "Atualização concluída", zh: "更新完成", es: "Actualización completada", de: "Update abgeschlossen", fr: "Mise à jour terminée", tr: "Güncelleme tamamlandı", tw: "更新完成", ko: "업데이트 완료", uk: "Оновлення завершено").into(),
            Err(ElevatedErr::Canceled) => t!("Обновление отменено.", "Update canceled.", ja: "更新がキャンセルされました。", pt: "Atualização cancelada.", zh: "已取消更新。", es: "Actualización cancelada.", de: "Update abgebrochen.", fr: "Mise à jour annulée.", tr: "Güncelleme iptal edildi.", tw: "已取消更新。", ko: "업데이트가 취소되었습니다.", uk: "Оновлення скасовано.").into(),
            Err(ElevatedErr::Missing) => t!("WinRust.exe не найден (возможно, удалён антивирусом).", "WinRust.exe not found (it may have been quarantined by antivirus).", ja: "WinRust.exe が見つかりません (ウイルス対策に隔離された可能性があります)。", pt: "WinRust.exe não encontrado (pode ter sido removido pelo antivírus).", zh: "未找到 WinRust.exe（可能已被杀毒软件隔离）。", es: "No se encontró WinRust.exe (puede haber sido bloqueado por el antivirus).", de: "WinRust.exe nicht gefunden (möglicherweise vom Antivirus entfernt).", fr: "WinRust.exe introuvable (peut-être mis en quarantaine par l’antivirus).", tr: "WinRust.exe bulunamadı (antivirüs tarafından karantinaya alınmış olabilir).", tw: "找不到 WinRust.exe（可能已被防毒軟體隔離）。", ko: "WinRust.exe를 찾을 수 없습니다 (백신에 의해 격리되었을 수 있습니다).", uk: "WinRust.exe не знайдено (можливо, видалений антивірусом).").into(),
            Err(ElevatedErr::TimedOut) => t!("Обновление не завершилось за 15 минут и может ещё идти в фоне: результат пока неизвестен.", "The update did not finish within 15 minutes and may still be running in the background: the result is not known yet.", zh: "更新 15 分钟还没结束，可能还在后台运行：结果还不确定。", tw: "更新 15 分鐘還沒結束，可能還在背景執行：結果還不確定。", uk: "Оновлення не завершилося за 15 хвилин і може ще йти у фоні: результат поки невідомий.").into(),
            Err(ElevatedErr::Blocked) => t!("Обновление заблокировано антивирусом.", "Update blocked by antivirus.", ja: "更新がウイルス対策ソフトによってブロックされました。", pt: "Atualização bloqueada pelo antivírus.", zh: "更新被杀毒软件阻止。", es: "Actualización bloqueada por el antivirus.", de: "Update vom Antivirus blockiert.", fr: "Mise à jour bloquée par l’antivirus.", tr: "Güncelleme antivirüs tarafından engellendi.", tw: "更新遭防毒軟體封鎖。", ko: "백신 프로그램에 의해 업데이트가 차단되었습니다.", uk: "Оновлення заблоковано антивірусом.").into(),
            _ => {
                let (disk_ts, _, disk_note) = winrust_common::install::read_update_state();
                let fresh_err = disk_ts.is_some_and(|ts| ts >= started_at) && !disk_note.is_empty() && !winrust_common::install::is_up_to_date(&disk_note) && !disk_note.starts_with("Update available:");
                let log_note = winrust_common::install::read_last_install_log_autoupdate().unwrap_or_default();
                if fresh_err {
                    winrust_common::install::friendly_update_error(&disk_note)
                } else if !log_note.is_empty() && !winrust_common::install::is_up_to_date(&log_note) {
                    winrust_common::install::friendly_update_error(&log_note)
                } else if used_legacy && !winrust_common::install::autoupdate_enabled() {
                    t!("Включите автообновление, чтобы обновиться с этой старой версии WinRust.", "Enable Auto-update to apply this update from the older installed WinRust release.", ja: "旧バージョンの WinRust から更新するには自動更新を有効にしてください。", pt: "Ative a atualização automática para atualizar a partir desta versão antiga.", zh: "请启用自动更新以从此旧版 WinRust 完成更新。", es: "Activa la actualización automática para actualizar desde esta versión anterior de WinRust.", de: "Aktivieren Sie Auto-Update, um von dieser älteren WinRust-Version zu aktualisieren.", fr: "Activez la mise à jour automatique pour mettre à jour depuis cette ancienne version de WinRust.", tr: "Bu eski WinRust sürümünden güncellemek için Otomatik güncellemeyi etkinleştirin.", tw: "請啟用自動更新以從此舊版 WinRust 完成更新。", ko: "이전 WinRust 버전에서 업데이트하려면 자동 업데이트를 켜세요.", uk: "Увімкніть автооновлення, щоб оновитися з цієї старішої версії WinRust.").into()
                } else {
                    t!("Ошибка обновления. Попробуйте снова позже.", "Update failed. Please try again later.", ja: "更新に失敗しました。しばらくしてから再試行してください。", pt: "Falha na atualização. Tente novamente mais tarde.", zh: "更新失败，请稍后重试。", es: "Error al actualizar. Inténtalo más tarde.", de: "Update fehlgeschlagen. Bitte später erneut versuchen.", fr: "Échec de la mise à jour. Réessayez plus tard.", tr: "Güncelleme başarısız. Lütfen daha sonra tekrar deneyin.", tw: "更新失敗，請稍後再試。", ko: "업데이트에 실패했습니다. 잠시 후 다시 시도하세요.", uk: "Помилка оновлення. Спробуйте пізніше.").into()
                }
            }
        };
        note(msg);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_apply_args_accepts_only_strict_versions() {
        assert_eq!(approved_apply_args("v0.8.9").as_deref(), Some("autoupdate approved v0.8.9"));
        for bad in ["", "v9.9.9 --lang=en", " v0.8.9", "\"v0.8.9\"", "v0.8.9\n", "+0.8.9", "arbitrary text"] {
            assert_eq!(approved_apply_args(bad), None, "expected None for {bad:?}");
        }
    }

    #[test]
    fn run_winrust_apply_bails_early_on_invalid_version() {
        for bad in ["", "v9.9.9 --lang=en", " v0.9.0 "] {
            run_winrust_apply(bad.into());
        }
        assert!(!APPLYING.load(std::sync::atomic::Ordering::Relaxed));
    }
}
