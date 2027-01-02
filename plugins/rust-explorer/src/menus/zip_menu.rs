//! The menu for rows inside a zip archive.
use super::*;

/// The menu for rows inside a zip. They are no shell items, so this is a small menu of our own.
pub(crate) fn zip_menu(h: HWND, paths: &[PathBuf], at: Option<POINT>) {
    let id = unsafe {
        let m = CreatePopupMenu();
        let items = [
            (1usize, "\u{E8E5}", t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "打开", es: "Abrir", de: "Öffnen", fr: "Ouvrir", tr: "Aç", tw: "開啟", ko: "열기", uk: "Відкрити")),
            (4, "\u{E749}", t!("Печать", "Print", ja: "印刷", pt: "Imprimir", zh: "打印", es: "Imprimir", de: "Drucken", fr: "Imprimer", tr: "Yazdır", tw: "列印", ko: "인쇄", uk: "Друк")),
            (2, "\u{E8C8}", t!("Копировать", "Copy", ja: "コピー", pt: "Copiar", zh: "复制", es: "Copiar", de: "Kopieren", fr: "Copier", tr: "Kopyala", tw: "複製", uk: "Копіювати")),
            (3, "\u{E896}", t!("Извлечь сюда", "Extract here", ja: "ここに展開", pt: "Extrair aqui", zh: "解压到此处", es: "Extraer aquí", de: "Hier entpacken", fr: "Extraire ici", tr: "Buraya çıkar", tw: "解壓縮至此處", uk: "Розпакувати сюди")),
        ];
        for (i, glyph, label) in items { menu::item(m, i, glyph, label, false); }
        menu::track_at(h, m, at)
    };
    let Some((arc, names)) = zip_names(paths) else { return };
    match id {
        1 => if let [p] = paths {
            let is_dir = ST.with_borrow(|st| st.rows.iter().any(|r| r.dir && crate::exact::row_path(&st.dir, &r.name) == *p));
            unsafe { activate(h, p.clone(), is_dir) };
        },
        2 => copy_paths(h, paths, false),
        4 => match materialize(&arc, &names) { // a real copy in the temp folder first, printed from there
            Ok(files) => if let Err(name) = sh::print_files(windows::Win32::Foundation::HWND(h), &files) {
                warn(h, &tf!("Не удалось напечатать «{name}». Проверьте, что принтер включён, и попробуйте ещё раз.", "Couldn't print \"{name}\". Check that the printer is on and try again.", ja: "「{name}」を印刷できませんでした。プリンターの電源が入っているか確認して、もう一度お試しください。", pt: "Não foi possível imprimir \"{name}\". Verifique se a impressora está ligada e tente de novo.", zh: "没能打印「{name}」。请检查打印机是否开机，再试一次。", es: "No se pudo imprimir «{name}». Comprueba que la impresora esté encendida e inténtalo de nuevo.", de: "„{name}“ konnte nicht gedruckt werden. Prüfen Sie, ob der Drucker eingeschaltet ist, und versuchen Sie es erneut.", fr: "Impossible d’imprimer « {name} ». Vérifiez que l’imprimante est allumée et réessayez.", tr: "\"{name}\" yazdırılamadı. Yazıcının açık olduğunu kontrol edip tekrar deneyin.", tw: "沒能列印「{name}」。請檢查印表機是否開機，再試一次。", ko: "\"{name}\"을(를) 인쇄하지 못했습니다. 프린터가 켜져 있는지 확인하고 다시 시도하세요.", uk: "Не вдалося надрукувати «{name}». Перевірте, чи принтер увімкнено, і спробуйте ще раз."));
            },
            Err(e) => warn(h, &e),
        },
        3 => {
            // next to the archive, in a new folder named after it
            let (Some(parent), Some(stem)) = (arc.parent(), arc.file_stem()) else { return };
            let out = jobs::free_name(parent, &stem.to_string_lossy(), true);
            jobs::extract_names(h as isize, arc, names, out);
        }
        _ => {}
    }
}
