//! "Fix the garbled name": a name that is mojibake on disk is shown repaired (see
//! `winrust_common::mojibake`), but the real name is only changed here, after the user confirms the
//! exact old and new names. Never offered in a collection (its originals are not renamed from there)
//! or inside an archive.
use super::*;

/// The menu row, when the single selected item's real name is certainly mojibake.
pub(super) fn fix_name_label(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?;
    winrust_common::mojibake::repaired_name(name)?;
    Some(t!("Исправить искажённое имя…", "Fix the garbled name…", ja: "文字化けした名前を直す…", pt: "Corrigir o nome ilegível…", zh: "修复乱码名…", es: "Corregir el nombre ilegible…", de: "Verstümmelten Namen reparieren…", fr: "Corriger le nom illisible…", tr: "Bozuk adı düzelt…", tw: "修復亂碼名稱…", ko: "깨진 이름 고치기…", uk: "Виправити спотворене ім’я…"))
}

/// Asks, then renames `path` to its repaired name. A name already taken is said plainly and nothing
/// is overwritten; the rename itself is the ordinary one, so it can be undone with Ctrl+Z.
pub(super) fn fix_name(h: HWND, path: &Path) {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return };
    let Some(fixed) = winrust_common::mojibake::repaired_name(name) else { return };
    let target = path.with_file_name(&fixed);
    if crate::exact::symlink_metadata(&target).is_ok() && !crate::jobs::is_itself(path, &target) {
        return warn(h, &tf!("Не переименовано: «{}» уже есть в этой папке, ничего не перезаписано.", "Not renamed: \u{201C}{}\u{201D} already exists in this folder; nothing was overwritten.", ja: "名前を変更しませんでした：「{}」はこのフォルダーに既にあります。上書きはしていません。", pt: "Não renomeado: \u{201C}{}\u{201D} já existe nesta pasta; nada foi substituído.", zh: "没有改名：「{}」在这个文件夹里已经存在，没有覆盖任何东西。", es: "No se renombró: \u{201C}{}\u{201D} ya existe en esta carpeta; no se sobrescribió nada.", de: "Nicht umbenannt: \u{201C}{}\u{201D} gibt es in diesem Ordner schon; nichts wurde überschrieben.", fr: "Non renommé : \u{201C}{}\u{201D} existe déjà dans ce dossier ; rien n’a été écrasé.", tr: "Yeniden adlandırılmadı: \u{201C}{}\u{201D} bu klasörde zaten var; hiçbir şeyin üzerine yazılmadı.", tw: "沒有改名：「{}」在這個資料夾裡已經存在，沒有覆寫任何東西。", ko: "이름을 바꾸지 않았습니다. \u{201C}{}\u{201D}이(가) 이 폴더에 이미 있어 아무것도 덮어쓰지 않았습니다.", uk: "Не перейменовано: «{}» уже є в цій теці; нічого не перезаписано.", fixed));
    }
    let question = tf!("Переименовать «{}» в «{}»?\n\nСейчас показывается исправленное имя, а на диске имя искажено. Это изменит настоящее имя; Ctrl+Z отменит.", "Rename \u{201C}{}\u{201D} to \u{201C}{}\u{201D}?\n\nThe repaired name is only shown for now; on disk the name is garbled. This changes the real name; Ctrl+Z undoes it.", ja: "「{}」を「{}」に名前変更しますか？\n\n今は直した名前が表示されているだけで、ディスク上の名前は文字化けしています。これで本当の名前が変わります。Ctrl+Z で戻せます。", pt: "Renomear \u{201C}{}\u{201D} para \u{201C}{}\u{201D}?\n\nPor agora o nome corrigido só é mostrado; no disco o nome está ilegível. Isto muda o nome real; Ctrl+Z desfaz.", zh: "把「{}」改名为「{}」吗？\n\n现在只是显示修复后的名字，磁盘上还是乱码名。这一步会真正改名；Ctrl+Z 可以撤销。", es: "¿Renombrar \u{201C}{}\u{201D} a \u{201C}{}\u{201D}?\n\nPor ahora el nombre corregido solo se muestra; en el disco el nombre está ilegible. Esto cambia el nombre real; Ctrl+Z lo deshace.", de: "\u{201C}{}\u{201D} in \u{201C}{}\u{201D} umbenennen?\n\nDer reparierte Name wird bisher nur angezeigt; auf der Platte ist der Name verstümmelt. Dies ändert den echten Namen; Strg+Z macht es rückgängig.", fr: "Renommer \u{201C}{}\u{201D} en \u{201C}{}\u{201D} ?\n\nPour l’instant le nom corrigé n’est qu’affiché ; sur le disque le nom est illisible. Ceci change le vrai nom ; Ctrl+Z annule.", tr: "\u{201C}{}\u{201D} adı \u{201C}{}\u{201D} olarak değiştirilsin mi?\n\nDüzeltilmiş ad şimdilik yalnızca gösteriliyor; diskteki ad bozuk. Bu, gerçek adı değiştirir; Ctrl+Z geri alır.", tw: "把「{}」改名為「{}」嗎？\n\n現在只是顯示修復後的名字，磁碟上還是亂碼名。這一步會真正改名；Ctrl+Z 可以復原。", ko: "\u{201C}{}\u{201D}의 이름을 \u{201C}{}\u{201D}(으)로 바꿀까요?\n\n지금은 고친 이름이 표시만 되고, 디스크의 이름은 깨져 있습니다. 이 작업은 실제 이름을 바꿉니다. Ctrl+Z로 되돌릴 수 있습니다.", uk: "Перейменувати «{}» на «{}»?\n\nЗараз виправлене ім’я лише показується, а на диску ім’я спотворене. Це змінить справжнє ім’я; Ctrl+Z скасує.", name, fixed);
    let title = t!("Исправить искажённое имя", "Fix the garbled name", ja: "文字化けした名前を直す", pt: "Corrigir o nome ilegível", zh: "修复乱码名", es: "Corregir el nombre ilegible", de: "Verstümmelten Namen reparieren", fr: "Corriger le nom illisible", tr: "Bozuk adı düzelt", tw: "修復亂碼名稱", ko: "깨진 이름 고치기", uk: "Виправити спотворене ім’я");
    let yes = unsafe { MessageBoxW(h, w(&question).as_ptr(), w(title).as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_SETFOREGROUND) } == IDYES;
    if !yes { return; }
    // the folder may have changed while the question was up: check the conflict once more, then rename
    if crate::exact::symlink_metadata(&target).is_ok() && !crate::jobs::is_itself(path, &target) {
        return warn(h, &tf!("Не переименовано: «{}» уже есть в этой папке, ничего не перезаписано.", "Not renamed: \u{201C}{}\u{201D} already exists in this folder; nothing was overwritten.", ja: "名前を変更しませんでした：「{}」はこのフォルダーに既にあります。上書きはしていません。", pt: "Não renomeado: \u{201C}{}\u{201D} já existe nesta pasta; nada foi substituído.", zh: "没有改名：「{}」在这个文件夹里已经存在，没有覆盖任何东西。", es: "No se renombró: \u{201C}{}\u{201D} ya existe en esta carpeta; no se sobrescribió nada.", de: "Nicht umbenannt: \u{201C}{}\u{201D} gibt es in diesem Ordner schon; nichts wurde überschrieben.", fr: "Non renommé : \u{201C}{}\u{201D} existe déjà dans ce dossier ; rien n’a été écrasé.", tr: "Yeniden adlandırılmadı: \u{201C}{}\u{201D} bu klasörde zaten var; hiçbir şeyin üzerine yazılmadı.", tw: "沒有改名：「{}」在這個資料夾裡已經存在，沒有覆寫任何東西。", ko: "이름을 바꾸지 않았습니다. \u{201C}{}\u{201D}이(가) 이 폴더에 이미 있어 아무것도 덮어쓰지 않았습니다.", uk: "Не перейменовано: «{}» уже є в цій теці; нічого не перезаписано.", fixed));
    }
    let (outcome, actual) = crate::desk::rename_file(h, &path.to_path_buf(), &fixed);
    match outcome {
        sh::Outcome::Done => {
            record_rename(path, actual.as_deref());
            let now = path.with_file_name(actual.as_deref().unwrap_or(&fixed));
            if desk() { reload(h); } else { reload_then(h, move || unsafe { select_paths(&[now]) }); }
        }
        sh::Outcome::Failed(e) if crate::exact::beyond_shell(path) => warn(h, &e),
        _ => {} // the shell reports its own failures; a cancelled rename does nothing
    }
}
