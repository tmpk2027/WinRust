//! "Run as administrator" / "Edit" / "Run with PowerShell" from the menus.
//!
//! These used to be one silent `ShellExecuteExW(verb)` call: no menu entry at all for a shortcut
//! (most desktop icons) or a `.ps1`, no fallback when the type has no `runas` verb registered
//! (`.ps1`, some `.bat` setups), and no word at all when Windows refused — the click simply did
//! nothing. Now the entry is offered for everything Windows offers it for, a refused verb falls
//! back to starting the right host program elevated (`cmd.exe /c`, PowerShell `-File`, the
//! shortcut's own target with its arguments), and a real failure says so in plain words.
//! A declined UAC prompt is not an error and is never asked twice.

use super::{link_details, link_path, system32};
use crate::*;

fn ext_of(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// (offers "Run as administrator", offers "Edit") for a file type; `target` is a shortcut's
/// target type, so a desktop shortcut to a program or script gets the entry too.
pub(super) fn verb_flags(ext: &str, target: Option<&str>) -> (bool, bool) {
    let runnable = |e: &str| matches!(e, "exe" | "com" | "scr" | "bat" | "cmd" | "ps1" | "msc" | "cpl" | "msi");
    let run = runnable(ext) || (ext == "lnk" && target.is_some_and(runnable));
    (run, matches!(ext, "bat" | "cmd" | "ps1"))
}

/// (offers "Run as administrator", offers "Edit"), resolving a shortcut to what it points at.
pub(crate) fn script_verbs(path: &Path) -> (bool, bool) {
    let ext = ext_of(path);
    let target = (ext == "lnk").then(|| link_path(path)).flatten().map(|t| ext_of(&t));
    verb_flags(&ext, target.as_deref())
}

fn quoted(path: &Path) -> String { format!("\"{}\"", path.display()) }

/// The host program to start when the shell verb itself is refused: (verb, file, parameters,
/// folder). `None` when the verb already was the direct start (an `.exe`), so a refusal there
/// is reported instead of prompting for UAC a second time.
fn fallback(verb: &str, path: &Path, target: Option<&(PathBuf, String, PathBuf)>, sys: &Path) -> Option<(String, PathBuf, String, PathBuf)> {
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let (file, args, work) = match target {
        // a shortcut: its target, with the shortcut's own arguments and working folder
        Some((t, a, w)) => (t.clone(), a.clone(), if w.as_os_str().is_empty() { dir.clone() } else { w.clone() }),
        None => (path.to_path_buf(), String::new(), dir.clone()),
    };
    let extra = if args.is_empty() { String::new() } else { format!(" {args}") };
    let host = |name: &str, params: String| Some((verb.to_string(), sys.join(name), params, work.clone()));
    match verb {
        "edit" => host("notepad.exe", quoted(&file)),
        "Windows.PowerShell.Run" => host(r"WindowsPowerShell\v1.0\powershell.exe", format!("-NoProfile -ExecutionPolicy Bypass -File {}{extra}", quoted(&file))),
        "runas" => match ext_of(&file).as_str() {
            // cmd's own quoting: /c ""path" args" keeps spaces in the path and the arguments apart
            "bat" | "cmd" => host("cmd.exe", format!("/c \"{}{extra}\"", quoted(&file))),
            "ps1" => host(r"WindowsPowerShell\v1.0\powershell.exe", format!("-NoProfile -ExecutionPolicy Bypass -File {}{extra}", quoted(&file))),
            "msc" => host("mmc.exe", format!("{}{extra}", quoted(&file))),
            "cpl" => host("control.exe", format!("{}{extra}", quoted(&file))),
            "msi" => host("msiexec.exe", format!("/i {}{extra}", quoted(&file))),
            // a shortcut to a program: start the target itself elevated, with its arguments
            "exe" | "com" | "scr" if target.is_some() => Some(("runas".into(), file, args, work)),
            _ => None,
        },
        _ => None,
    }
}

/// One `ShellExecuteExW` with no shell error dialog of its own (the caller reports in plain
/// words) and the owner window brought forward first, so the UAC prompt is not left behind
/// the desktop. Err is the Windows error code; ERROR_CANCELLED means the user said no.
fn shell_execute(h: HWND, verb: &str, file: &Path, params: &str, dir: &Path) -> Result<(), u32> {
    let (v, f, a, d) = (w(verb), w(&file.to_string_lossy()), w(params), w(&dir.to_string_lossy()));
    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = 0x0000_0100 | 0x0000_0400; // SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI
    sei.hwnd = h;
    sei.lpVerb = v.as_ptr();
    sei.lpFile = f.as_ptr();
    sei.lpParameters = if params.is_empty() { ptr::null() } else { a.as_ptr() };
    sei.lpDirectory = if dir.as_os_str().is_empty() { ptr::null() } else { d.as_ptr() };
    sei.nShow = SW_SHOWNORMAL;
    unsafe {
        let _ = SetForegroundWindow(h);
        if ShellExecuteExW(&mut sei) != 0 { Ok(()) } else { Err(GetLastError()) }
    }
}

pub(crate) fn run_verb(h: HWND, path: &Path, verb: &str) {
    let base = std::env::current_dir().unwrap_or_default();
    let path = sh::normalize_shell_path(path, &base);
    if !sh::missing_paths(std::slice::from_ref(&path), &base, |p| crate::exact::symlink_metadata(p).is_ok()).is_empty() {
        let names = path.to_string_lossy();
        return warn(h, &tf!("Не удалось найти файл: {names}. Возможно, его переместили или удалили. Обновите список и попробуйте ещё раз.", "Couldn't find the file: {names}. It may have been moved or deleted. Refresh the list and try again.", ja: "ファイルが見つかりません: {names}。移動または削除された可能性があります。一覧を更新して、もう一度お試しください。", pt: "Não foi possível encontrar o arquivo: {names}. Ele pode ter sido movido ou excluído. Atualize a lista e tente de novo.", zh: "找不到这个文件：{names}。它可能已被移动或删除。刷新列表后再试一次。", es: "No se encontró el archivo: {names}. Puede que se haya movido o eliminado. Actualiza la lista e inténtalo de nuevo.", de: "Die Datei wurde nicht gefunden: {names}. Sie wurde vielleicht verschoben oder gelöscht. Aktualisieren Sie die Liste und versuchen Sie es erneut.", fr: "Fichier introuvable : {names}. Il a peut-être été déplacé ou supprimé. Actualisez la liste et réessayez.", tr: "Dosya bulunamadı: {names}. Taşınmış veya silinmiş olabilir. Listeyi yenileyip tekrar deneyin.", tw: "找不到這個檔案：{names}。它可能已被移動或刪除。重新整理清單後再試一次。", ko: "파일을 찾을 수 없습니다: {names}. 이동되었거나 삭제되었을 수 있습니다. 목록을 새로 고친 뒤 다시 시도하세요.", uk: "Не вдалося знайти файл: {names}. Можливо, його перемістили або видалили. Оновіть список і спробуйте ще раз."));
    }
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let err = match shell_execute(h, verb, &path, "", &dir) {
        Ok(()) => return,
        Err(e) if e == ERROR_CANCELLED => return, // the user said no in the UAC prompt
        Err(e) => e,
    };
    // the verb is not registered for this type, or its handler refused: start the host directly
    let target = (ext_of(&path) == "lnk").then(|| link_details(&path)).flatten();
    if let Some(sys) = system32() {
        if let Some((v, file, params, work)) = fallback(verb, &path, target.as_ref(), &sys) {
            match shell_execute(h, &v, &file, &params, &work) {
                Ok(()) => return,
                Err(e) if e == ERROR_CANCELLED => return,
                Err(_) => {}
            }
        }
    }
    let name = path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
    let code = err;
    warn(h, &tf!("Не удалось открыть «{name}» (ошибка {code}). Если Windows спрашивала разрешение администратора, нажмите «Да». Если не спрашивала, проверьте, не блокирует ли файл антивирус, и попробуйте ещё раз.", "Couldn't open \"{name}\" (error {code}). If Windows asked for administrator permission, choose Yes. If it did not ask, check that antivirus is not blocking the file, then try again.", ja: "「{name}」を開けませんでした（エラー {code}）。管理者の許可を求められたら「はい」を選んでください。求められなかった場合は、ウイルス対策ソフトがブロックしていないか確認して、もう一度お試しください。", pt: "Não foi possível abrir \"{name}\" (erro {code}). Se o Windows pediu permissão de administrador, escolha Sim. Se não pediu, verifique se o antivírus não está bloqueando o arquivo e tente de novo.", zh: "没能打开「{name}」（错误 {code}）。如果 Windows 弹了管理员确认，请点「是」；如果没弹，检查一下杀毒软件有没有拦截，再试一次。", es: "No se pudo abrir «{name}» (error {code}). Si Windows pidió permiso de administrador, elige Sí. Si no lo pidió, comprueba que el antivirus no esté bloqueando el archivo e inténtalo de nuevo.", de: "„{name}“ konnte nicht geöffnet werden (Fehler {code}). Wenn Windows nach Administratorrechten gefragt hat, wählen Sie Ja. Wenn nicht, prüfen Sie, ob ein Antivirenprogramm die Datei blockiert, und versuchen Sie es erneut.", fr: "Impossible d’ouvrir « {name} » (erreur {code}). Si Windows a demandé l’autorisation administrateur, choisissez Oui. Sinon, vérifiez que l’antivirus ne bloque pas le fichier, puis réessayez.", tr: "\"{name}\" açılamadı (hata {code}). Windows yönetici izni sorduysa Evet'i seçin. Sormadıysa antivirüsün dosyayı engellemediğini kontrol edip tekrar deneyin.", tw: "沒能開啟「{name}」（錯誤 {code}）。如果 Windows 跳出系統管理員確認，請點「是」；如果沒跳，檢查防毒軟體有沒有攔截，再試一次。", ko: "\"{name}\"을(를) 열 수 없습니다(오류 {code}). Windows가 관리자 권한을 물었다면 예를 선택하세요. 묻지 않았다면 백신 프로그램이 파일을 막고 있지 않은지 확인한 뒤 다시 시도하세요.", uk: "Не вдалося відкрити «{name}» (помилка {code}). Якщо Windows питала дозвіл адміністратора, натисніть «Так». Якщо не питала, перевірте, чи не блокує файл антивірус, і спробуйте ще раз."));
}

#[cfg(test)]
mod runas_tests {
    use super::*;
    use std::path::{Path, PathBuf};

    #[test]
    fn shortcuts_and_scripts_offer_run_as_administrator() {
        assert_eq!(verb_flags("bat", None), (true, true));
        assert_eq!(verb_flags("ps1", None), (true, true));
        assert_eq!(verb_flags("exe", None), (true, false));
        assert_eq!(verb_flags("lnk", Some("exe")), (true, false));
        assert_eq!(verb_flags("lnk", Some("bat")), (true, false));
        assert_eq!(verb_flags("lnk", Some("txt")), (false, false));
        assert_eq!(verb_flags("lnk", None), (false, false));
        assert_eq!(verb_flags("txt", None), (false, false));
    }

    #[test]
    fn a_refused_verb_starts_the_right_host_elevated() {
        let sys = Path::new(r"C:\Windows\System32");
        let bat = fallback("runas", Path::new(r"C:\my tools\clean up.bat"), None, sys).unwrap();
        assert_eq!(bat.1, sys.join("cmd.exe"));
        assert_eq!(bat.2, r#"/c ""C:\my tools\clean up.bat"""#);
        assert_eq!(bat.3, Path::new(r"C:\my tools"));
        let ps1 = fallback("runas", Path::new(r"C:\a\fix.ps1"), None, sys).unwrap();
        assert!(ps1.1.ends_with(r"WindowsPowerShell\v1.0\powershell.exe"));
        assert!(ps1.2.contains(r#"-File "C:\a\fix.ps1""#));
        // a plain program was already started directly: no second UAC prompt
        assert!(fallback("runas", Path::new(r"C:\a\app.exe"), None, sys).is_none());
        // a shortcut to a program keeps its arguments and working folder
        let target = (PathBuf::from(r"C:\a\app.exe"), "--fast".to_string(), PathBuf::from(r"C:\a"));
        let lnk = fallback("runas", Path::new(r"C:\Users\me\Desktop\App.lnk"), Some(&target), sys).unwrap();
        assert_eq!((lnk.1.as_path(), lnk.2.as_str(), lnk.3.as_path()), (Path::new(r"C:\a\app.exe"), "--fast", Path::new(r"C:\a")));
    }
}
