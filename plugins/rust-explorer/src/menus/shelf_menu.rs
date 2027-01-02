//! The shelf's menu adapter: labels and the folder menu's paste/clear rows.
//! All list logic and storage live in `crate::shelf`; this file only talks to menus,
//! the clipboard and the ordinary paste, so conflicts, progress and undo behave
//! exactly as with Ctrl+V.
use super::*;
use std::io;

pub(crate) fn shelf_add_label() -> &'static str {
    t!("На полку", "Add to shelf", ja: "シェルフに追加", pt: "Adicionar à prateleira", zh: "加入暂存架", es: "Añadir al estante", de: "Ins Regal legen", fr: "Ajouter à l’étagère", tr: "Rafa ekle", tw: "加入暫存架", ko: "선반에 추가", uk: "На полицю")
}

fn paste_label(n: usize) -> String {
    tf!("Вставить с полки ({} шт.)", "Paste shelf here ({} items)", ja: "シェルフをここに貼り付け ({} 件)", pt: "Colar a prateleira aqui ({} itens)", zh: "把暂存架粘贴到此处（{} 项）", es: "Pegar el estante aquí ({} elementos)", de: "Regal hier einfügen ({} Elemente)", fr: "Coller l’étagère ici ({} éléments)", tr: "Rafı buraya yapıştır ({} öğe)", tw: "把暫存架貼上到此處（{} 個項目）", ko: "선반을 여기에 붙여넣기 ({}개)", uk: "Вставити з полиці сюди ({} шт.)", n)
}

fn clear_label(n: usize) -> String {
    tf!("Очистить полку ({} шт.)", "Clear shelf ({} items)", ja: "シェルフを空にする ({} 件)", pt: "Esvaziar a prateleira ({} itens)", zh: "清空暂存架（{} 项）", es: "Vaciar el estante ({} elementos)", de: "Regal leeren ({} Elemente)", fr: "Vider l’étagère ({} éléments)", tr: "Rafı temizle ({} öğe)", tw: "清空暫存架（{} 個項目）", ko: "선반 비우기 ({}개)", uk: "Очистити полицю ({} шт.)", n)
}

fn gone_text() -> &'static str {
    t!("Всё с полки уже удалено; полка очищена.", "Everything on the shelf is gone; the shelf was cleared.", ja: "シェルフの項目はすべて無くなっていたため、シェルフを空にしました。", pt: "Tudo o que estava na prateleira já não existe; a prateleira foi esvaziada.", zh: "暂存架上的东西都已经不在了，暂存架已清空。", es: "Todo lo del estante ya no existe; el estante se vació.", de: "Alles im Regal ist weg; das Regal wurde geleert.", fr: "Tout ce qui était sur l’étagère a disparu ; l’étagère a été vidée.", tr: "Raftaki her şey gitmiş; raf temizlendi.", tw: "暫存架上的東西都已經不在了，暫存架已清空。", ko: "선반의 항목이 모두 사라져 선반을 비웠습니다.", uk: "Все з полиці вже видалено; полицю очищено.")
}

pub(crate) fn shelf_save_error(e: &io::Error) -> String {
    tf!("Не удалось сохранить полку: {}", "Couldn't save the shelf: {}", ja: "シェルフを保存できませんでした: {}", pt: "Não foi possível salvar a prateleira: {}", zh: "无法保存暂存架：{}", es: "No se pudo guardar el estante: {}", de: "Das Regal konnte nicht gespeichert werden: {}", fr: "Impossible d’enregistrer l’étagère : {}", tr: "Raf kaydedilemedi: {}", tw: "無法儲存暫存架：{}", ko: "선반을 저장할 수 없습니다: {}", uk: "Не вдалося зберегти полицю: {}", e)
}

/// The folder menu's shelf rows (92 paste here, 93 clear), only while the shelf holds anything.
pub(crate) unsafe fn shelf_append_bg(m: HMENU) {
    let n = shelf::count();
    if n > 0 && !in_zip() { unsafe { menu::item(m, 92, "\u{E8C8}", &paste_label(n), false) }; }
    if n > 0 { unsafe { menu::item(m, 93, "\u{E74D}", &clear_label(n), false) }; }
}

/// Pastes the whole shelf into `dir` through the clipboard and the ordinary paste.
pub(crate) fn shelf_paste_bg(h: HWND, dir: &PathBuf) {
    match shelf::live() {
        Ok((paths, backup)) if paths.is_empty() => {
            if let Some(backup) = backup { backup_warn(h, &backup); }
            warn(h, gone_text());
        }
        Ok((paths, backup)) => {
            if let Some(backup) = backup { backup_warn(h, &backup); }
            match sh::clip_set(h, &paths, false) {
                Ok(()) => paste_here(h, dir),
                Err(e) => warn(h, &e.message()),
            }
        }
        Err(e) => warn(h, &shelf_save_error(&e)),
    }
}

pub(crate) fn shelf_clear_bg(h: HWND) {
    match shelf::clear() {
        Ok(Some(backup)) => backup_warn(h, &backup),
        Ok(None) => {}
        Err(e) => warn(h, &shelf_save_error(&e)),
    }
}
