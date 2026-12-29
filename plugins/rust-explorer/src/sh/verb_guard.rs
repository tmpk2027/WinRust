//! What is answered before a shell verb runs: a file that is gone, and printing a phone's file.
//! Kept apart from `menu.rs` (ADR-0001); the pure path rules live in `menu_util.rs`.

use std::path::PathBuf;
use windows::Win32::Foundation::HWND;
use super::{is_portable, menu::MenuTarget, menu_util::{verb_needs_existing_file, missing_paths, print_files}};

/// Before a verb runs: a file that is gone, and printing a phone's file, are answered here in
/// plain words instead of by Windows' handler ("Windows cannot find this picture"). True = the
/// verb may run. Runs on the menu's own thread: a phone's items live in the main thread's TLS,
/// which is where its menu already runs (`show_inline`).
pub(super) fn preflight(hwnd: HWND, target: &MenuTarget, verb: Option<&str>) -> bool {
    let Some(verb) = verb else { return true };
    let paths = target.paths();
    if matches!(verb, "print" | "printto") && paths.iter().any(is_portable) {
        print_portable(hwnd, paths, verb);
        return false;
    }
    if !verb_needs_existing_file(verb) { return true; }
    let base = std::env::current_dir().unwrap_or_default();
    let missing = missing_paths(paths, &base, |p| crate::exact::symlink_metadata(p).is_ok());
    if missing.is_empty() { return true; }
    let names = missing.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join(", ");
    crate::warn(hwnd.0, &winrust_common::tf!("Не удалось найти файл: {names}. Возможно, его переместили или удалили. Обновите список и попробуйте ещё раз.", "Couldn't find the file: {names}. It may have been moved or deleted. Refresh the list and try again.", ja: "ファイルが見つかりません: {names}。移動または削除された可能性があります。一覧を更新して、もう一度お試しください。", pt: "Não foi possível encontrar o arquivo: {names}. Ele pode ter sido movido ou excluído. Atualize a lista e tente de novo.", zh: "找不到这个文件：{names}。它可能已被移动或删除。刷新列表后再试一次。", es: "No se encontró el archivo: {names}. Puede que se haya movido o eliminado. Actualiza la lista e inténtalo de nuevo.", de: "Die Datei wurde nicht gefunden: {names}. Sie wurde vielleicht verschoben oder gelöscht. Aktualisieren Sie die Liste und versuchen Sie es erneut.", fr: "Fichier introuvable : {names}. Il a peut-être été déplacé ou supprimé. Actualisez la liste et réessayez.", tr: "Dosya bulunamadı: {names}. Taşınmış veya silinmiş olabilir. Listeyi yenileyip tekrar deneyin.", tw: "找不到這個檔案：{names}。它可能已被移動或刪除。重新整理清單後再試一次。", ko: "파일을 찾을 수 없습니다: {names}. 이동되었거나 삭제되었을 수 있습니다. 목록을 새로 고친 뒤 다시 시도하세요.", uk: "Не вдалося знайти файл: {names}. Можливо, його перемістили або видалили. Оновіть список і спробуйте ще раз."));
    false
}

/// Printing files that include a phone's: each phone file is copied to a temp folder through the
/// Shell first (as opening one does), then printed from disk in its own folder. `printto` needs
/// a printer name only the Shell's drop target knows, so that one says so instead of guessing.
fn print_portable(hwnd: HWND, paths: &[PathBuf], verb: &str) {
    if verb == "printto" {
        crate::warn(hwnd.0, winrust_common::t!("Файл на телефоне нельзя отправить прямо на принтер. Сначала скопируйте его на компьютер, затем печатайте.", "A file on a phone cannot be sent straight to a printer. Copy it to this computer first, then print it.", ja: "スマートフォン上のファイルは直接プリンターに送れません。先にこのコンピューターにコピーしてから印刷してください。", pt: "Um arquivo no telefone não pode ser enviado direto para a impressora. Copie-o para este computador primeiro e depois imprima.", zh: "手机里的文件不能直接发到打印机。请先把它复制到电脑上，再打印。", es: "Un archivo del teléfono no se puede enviar directamente a la impresora. Cópialo primero a este equipo y luego imprímelo.", de: "Eine Datei auf dem Telefon kann nicht direkt an einen Drucker gesendet werden. Kopieren Sie sie zuerst auf diesen Computer und drucken Sie sie dann.", fr: "Un fichier sur le téléphone ne peut pas être envoyé directement à une imprimante. Copiez-le d’abord sur cet ordinateur, puis imprimez-le.", tr: "Telefondaki bir dosya doğrudan yazıcıya gönderilemez. Önce bu bilgisayara kopyalayın, sonra yazdırın.", tw: "手機裡的檔案不能直接傳到印表機。請先把它複製到電腦上，再列印。", ko: "휴대폰의 파일은 프린터로 바로 보낼 수 없습니다. 먼저 이 컴퓨터로 복사한 뒤 인쇄하세요.", uk: "Файл на телефоні не можна надіслати просто на принтер. Спочатку скопіюйте його на цей комп’ютер, а потім друкуйте."));
        return;
    }
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let out = std::env::temp_dir().join("WinRust-print")
        .join(format!("{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let mut ready: Vec<PathBuf> = vec![];
    for p in paths {
        if !is_portable(p) { ready.push(p.clone()); continue; }
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "print".into());
        let dest = out.join(&name);
        let copied = std::fs::create_dir_all(&out).is_ok()
            && matches!(super::copy_as(hwnd.0, p, &dest), super::Outcome::Done) && dest.is_file();
        if copied { ready.push(dest); } else {
            crate::warn(hwnd.0, &winrust_common::tf!("Не удалось скопировать «{name}» с телефона для печати. Скопируйте файл на компьютер вручную, затем печатайте.", "Couldn't copy \"{name}\" from the phone for printing. Copy the file to this computer yourself, then print it.", ja: "印刷のために「{name}」をスマートフォンからコピーできませんでした。ファイルを手動でこのコンピューターにコピーしてから印刷してください。", pt: "Não foi possível copiar \"{name}\" do telefone para imprimir. Copie o arquivo para este computador manualmente e depois imprima.", zh: "没能把「{name}」从手机复制出来打印。请手动把文件复制到电脑上，再打印。", es: "No se pudo copiar «{name}» del teléfono para imprimir. Copia el archivo a este equipo manualmente y luego imprímelo.", de: "„{name}“ konnte zum Drucken nicht vom Telefon kopiert werden. Kopieren Sie die Datei selbst auf diesen Computer und drucken Sie sie dann.", fr: "Impossible de copier « {name} » depuis le téléphone pour l’imprimer. Copiez le fichier vous-même sur cet ordinateur, puis imprimez-le.", tr: "\"{name}\" yazdırmak için telefondan kopyalanamadı. Dosyayı kendiniz bu bilgisayara kopyalayın, sonra yazdırın.", tw: "沒能把「{name}」從手機複製出來列印。請手動把檔案複製到電腦上，再列印。", ko: "인쇄를 위해 휴대폰에서 \"{name}\"을(를) 복사하지 못했습니다. 파일을 직접 이 컴퓨터로 복사한 뒤 인쇄하세요.", uk: "Не вдалося скопіювати «{name}» з телефона для друку. Скопіюйте файл на цей комп’ютер вручну, а потім друкуйте."));
            return;
        }
    }
    if let Err(name) = print_files(hwnd, &ready) {
        crate::warn(hwnd.0, &winrust_common::tf!("Не удалось напечатать «{name}». Проверьте, что принтер включён, и попробуйте ещё раз.", "Couldn't print \"{name}\". Check that the printer is on and try again.", ja: "「{name}」を印刷できませんでした。プリンターの電源が入っているか確認して、もう一度お試しください。", pt: "Não foi possível imprimir \"{name}\". Verifique se a impressora está ligada e tente de novo.", zh: "没能打印「{name}」。请检查打印机是否开机，再试一次。", es: "No se pudo imprimir «{name}». Comprueba que la impresora esté encendida e inténtalo de nuevo.", de: "„{name}“ konnte nicht gedruckt werden. Prüfen Sie, ob der Drucker eingeschaltet ist, und versuchen Sie es erneut.", fr: "Impossible d’imprimer « {name} ». Vérifiez que l’imprimante est allumée et réessayez.", tr: "\"{name}\" yazdırılamadı. Yazıcının açık olduğunu kontrol edip tekrar deneyin.", tw: "沒能列印「{name}」。請檢查印表機是否開機，再試一次。", ko: "\"{name}\"을(를) 인쇄하지 못했습니다. 프린터가 켜져 있는지 확인하고 다시 시도하세요.", uk: "Не вдалося надрукувати «{name}». Перевірте, чи принтер увімкнено, і спробуйте ще раз."));
    }
}

/// Verbs answered by WinRust itself on the main thread instead of `InvokeCommand` from the
/// menu's worker/host window: "properties" failed from there, and "runas" needs its UAC prompt
/// owned by the foreground window, not by a thread that is about to exit. One selected file only.
pub(super) fn intercepted_verb(target: &MenuTarget, verb: Option<&str>) -> Option<u32> {
    if target.paths().len() != 1 { return None; }
    // A folder's open/explore verbs belong to Explorer's handler: invoking them rebounds to a native
    // window whenever the folder binding is not ours. Open it ourselves instead; files pass through.
    if matches!(verb, Some("open" | "explore" | "opennew" | "opennewwindow")) && target.paths()[0].is_dir() {
        return Some(crate::MENU_OPEN);
    }
    match verb {
        Some("runas") => Some(crate::MENU_RUNAS),
        Some("edit") => Some(crate::MENU_EDIT),
        Some("windows.powershell.run") => Some(crate::MENU_PS_RUN),
        _ => None,
    }
}

