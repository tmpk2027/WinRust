//! The virtual collections' menus (collections.rs): pick one to open, add the selection to
//! one, create / rename / delete a collection. Deleting a collection or removing items from
//! it only drops references; the original files are never moved or deleted here.
use super::*;

pub(crate) fn collections_label() -> &'static str {
    t!("Коллекции", "Collections", ja: "コレクション", pt: "Coleções", zh: "虚拟集合", es: "Colecciones", de: "Sammlungen", fr: "Collections", tr: "Koleksiyonlar", tw: "虛擬集合", ko: "컬렉션", uk: "Колекції")
}

pub(crate) fn collection_add_label() -> &'static str {
    t!("В коллекцию…", "Add to collection…", ja: "コレクションに追加…", pt: "Adicionar à coleção…", zh: "加入集合…", es: "Añadir a la colección…", de: "Zur Sammlung hinzufügen…", fr: "Ajouter à la collection…", tr: "Koleksiyona ekle…", tw: "加入集合…", ko: "컬렉션에 추가…", uk: "До колекції…")
}

pub(crate) fn collection_remove_label() -> &'static str {
    t!("Убрать из коллекции", "Remove from collection", ja: "コレクションから外す", pt: "Remover da coleção", zh: "从集合中移除（不删原文件）", es: "Quitar de la colección", de: "Aus Sammlung entfernen", fr: "Retirer de la collection", tr: "Koleksiyondan kaldır", tw: "從集合中移除（不刪原檔案）", ko: "컬렉션에서 제거", uk: "Прибрати з колекції")
}

fn new_label() -> &'static str {
    t!("Новая коллекция…", "New collection…", ja: "新しいコレクション…", pt: "Nova coleção…", zh: "新建集合…", es: "Nueva colección…", de: "Neue Sammlung…", fr: "Nouvelle collection…", tr: "Yeni koleksiyon…", tw: "新增集合…", ko: "새 컬렉션…", uk: "Нова колекція…")
}

fn save_error(e: &std::io::Error) -> String {
    tf!("Не удалось сохранить коллекции: {}", "Couldn't save the collections: {}", ja: "コレクションを保存できませんでした: {}", pt: "Não foi possível salvar as coleções: {}", zh: "无法保存集合：{}", es: "No se pudieron guardar las colecciones: {}", de: "Sammlungen konnten nicht gespeichert werden: {}", fr: "Impossible d’enregistrer les collections : {}", tr: "Koleksiyonlar kaydedilemedi: {}", tw: "無法儲存集合：{}", ko: "컬렉션을 저장할 수 없습니다: {}", uk: "Не вдалося зберегти колекції: {}", e)
}

fn name_taken(h: HWND) {
    warn(h, t!("Такая коллекция уже есть, или имя не подходит.", "That collection already exists, or the name does not fit.", ja: "そのコレクションは既にあるか、名前が使えません。", pt: "Essa coleção já existe, ou o nome não serve.", zh: "已有同名集合，或这个名字不能用。", es: "Esa colección ya existe, o el nombre no sirve.", de: "Diese Sammlung gibt es schon, oder der Name passt nicht.", fr: "Cette collection existe déjà, ou le nom ne convient pas.", tr: "Bu koleksiyon zaten var ya da ad uygun değil.", tw: "已有同名集合，或這個名稱不能用。", ko: "그 컬렉션이 이미 있거나 이름을 쓸 수 없습니다.", uk: "Така колекція вже є, або ім’я не підходить."));
}

fn dropped_warn(h: HWND, d: collections::Dropped) {
    if d != collections::Dropped::default() {
        let file = collections::file_path().map_or_else(|| "collections.txt".into(), |f| f.display().to_string());
        warn(h, &tf!("В {} больше, чем помещается: {} коллекций и {} элементов сверх предела не показаны. Добавлять и создавать нельзя, пока файл не урежут; удаление коллекции или элементов сначала сохранит весь оригинал рядом как collections.txt.over (или .over-1 и так далее) и покажет точный путь резервной копии.", "{} holds more than fits: {} collection(s) and {} item(s) over the limit are not shown. Adding and creating are refused until the file is trimmed; deleting a collection or removing items first keeps the whole original beside it as collections.txt.over (or .over-1 and so on) and shows the exact backup path.", zh: "{} 超出上限：有 {} 个集合、{} 项没显示。整理该文件前不能加入或新建；删除集合或移除引用时，会先把整份原文件备份到同目录的 collections.txt.over（或 .over-1 等），并显示备份的准确路径，超限部分可从那里找回。", tw: "{} 超出上限：有 {} 個集合、{} 個項目沒有顯示。整理該檔案前不能加入或新增；刪除集合或移除引用時，會先把整份原檔案備份到同目錄的 collections.txt.over（或 .over-1 等），並顯示備份的準確路徑，超限部分可從那裡找回。", uk: "У {} більше, ніж вміщається: {} колекцій і {} елементів понад межу не показано. Додавати і створювати не можна, доки файл не вкоротять; видалення колекції або елементів спочатку збереже весь оригінал поруч як collections.txt.over (або .over-1 тощо) і покаже точний шлях резервної копії.", file, d.collections, d.items));
    }
}

/// The exact `.over` backup a shrinking rewrite made, so the over-limit part can be found again.
pub(crate) fn backup_warn(h: HWND, backup: &Path) {
    warn(h, &tf!("Оригинал содержал больше, чем помещается, или не читался целиком, поэтому перед перезаписью весь оригинал сохранён как:\n{}\nЧтобы вернуть непоказанную часть, откройте этот файл резервной копии или переименуйте его обратно в исходное имя.", "The original held more than fits, or could not be read in full, so before the rewrite the whole original was kept as:\n{}\nTo recover the part that was not shown, open that backup file, or rename it back to the original name.", zh: "原文件有超出上限或无法完整读入的内容，改写前已把整份原文件备份到：\n{}\n要找回没显示的部分，打开这个备份文件查看，或把它改名回原文件名。", tw: "原檔案有超出上限或無法完整讀入的內容，改寫前已把整份原檔案備份到：\n{}\n要找回沒有顯示的部分，開啟這個備份檔案查看，或把它改名回原檔名。", uk: "Оригінал містив більше, ніж вміщається, або не читався повністю, тому перед перезаписом весь оригінал збережено як:\n{}\nЩоб повернути непоказану частину, відкрийте цей файл резервної копії або перейменуйте його назад у вихідне ім’я.", backup.display()));
}

fn outcome_warn(h: HWND, out: collections::AddOutcome) {
    use collections::AddOutcome::*;
    match out {
        Added(_) => {}
        AlreadyThere => warn(h, t!("Это уже есть в коллекции.", "That is already in the collection.", ja: "すでにコレクションにあります。", pt: "Isso já está na coleção.", zh: "集合里已经有这些了。", es: "Eso ya está en la colección.", de: "Das ist schon in der Sammlung.", fr: "C’est déjà dans la collection.", tr: "Bu zaten koleksiyonda.", tw: "集合裡已經有這些了。", ko: "이미 컬렉션에 있습니다.", uk: "Це вже є в колекції.")),
        BadName => name_taken(h),
        CollectionLimit => warn(h, t!("Коллекций уже 64 — предел. Удалите одну, чтобы создать новую.", "There are already 64 collections, the limit. Delete one to make a new one.", ja: "コレクションはすでに上限の 64 件です。新しく作るには 1 件削除してください。", pt: "Já há 64 coleções, o limite. Exclua uma para criar outra.", zh: "集合已经有 64 个，到上限了。删掉一个才能新建。", es: "Ya hay 64 colecciones, el límite. Borra una para crear otra.", de: "Es gibt schon 64 Sammlungen, das Limit. Löschen Sie eine, um eine neue anzulegen.", fr: "Il y a déjà 64 collections, la limite. Supprimez-en une pour en créer une nouvelle.", tr: "Zaten 64 koleksiyon var, sınır bu. Yeni biri için birini silin.", tw: "集合已經有 64 個，到上限了。刪掉一個才能新增。", ko: "컬렉션이 이미 한도인 64개입니다. 새로 만들려면 하나를 삭제하세요.", uk: "Колекцій уже 64 — межа. Видаліть одну, щоб створити нову.")),
        ItemLimit(n) => warn(h, &tf!("В коллекции уже 2048 элементов — предел; добавлено только {}.", "The collection already holds 2048 items, the limit; only {} were added.", ja: "コレクションにはすでに上限の 2048 件があります。追加できたのは {} 件だけです。", pt: "A coleção já tem 2048 itens, o limite; só {} foram adicionados.", zh: "集合里已经有 2048 项，到上限了；这次只加入了 {} 项。", es: "La colección ya tiene 2048 elementos, el límite; solo se añadieron {}.", de: "Die Sammlung enthält schon 2048 Elemente, das Limit; nur {} wurden hinzugefügt.", fr: "La collection contient déjà 2048 éléments, la limite ; seuls {} ont été ajoutés.", tr: "Koleksiyonda zaten sınır olan 2048 öğe var; yalnızca {} eklendi.", tw: "集合裡已經有 2048 個項目，到上限了；這次只加入了 {} 個。", ko: "컬렉션에 이미 한도인 2048개 항목이 있습니다. {}개만 추가됐습니다.", uk: "У колекції вже 2048 елементів — межа; додано лише {}.", n)),
    }
}

/// Asks for a collection name; None when cancelled.
fn ask_name(h: HWND, title: &str, initial: &str) -> Option<String> {
    crate::dnr::ask(h, title, initial).and_then(|s| collections::valid_name(&s))
}

/// Menu ids: 1..=64 open/add the collection at that place, then the fixed rows.
const NEW: usize = 100;
const RENAME: usize = 101;
const DELETE: usize = 102;
const SORT: usize = 103;

fn pick_menu(h: HWND, all: &[collections::Collection], current: Option<&str>) -> usize {
    unsafe {
        let m = CreatePopupMenu();
        for (i, c) in all.iter().enumerate() {
            let label = tf!("{} ({})", "{} ({})", zh: "{}（{} 项）", tw: "{}（{} 個項目）", c.name, c.items.len());
            menu::item(m, i + 1, "\u{E8B7}", &label, current.is_some_and(|n| n.eq_ignore_ascii_case(&c.name)));
        }
        if !all.is_empty() { menu::sep(m); }
        menu::item(m, NEW, "\u{E710}", new_label(), false);
        if current.is_some() {
            menu::sep(m);
            menu::item(m, RENAME, "\u{E8AC}", t!("Переименовать эту коллекцию…", "Rename this collection…", ja: "このコレクションの名前を変更…", pt: "Renomear esta coleção…", zh: "重命名当前集合…", es: "Renombrar esta colección…", de: "Diese Sammlung umbenennen…", fr: "Renommer cette collection…", tr: "Bu koleksiyonu yeniden adlandır…", tw: "重新命名目前集合…", ko: "이 컬렉션 이름 바꾸기…", uk: "Перейменувати цю колекцію…"), false);
            menu::item(m, SORT, "\u{E8CB}", t!("Сортировать по имени и сохранить", "Sort by name and save", ja: "名前順に並べて保存", pt: "Ordenar por nome e salvar", zh: "按名称排序并保存", es: "Ordenar por nombre y guardar", de: "Nach Namen sortieren und speichern", fr: "Trier par nom et enregistrer", tr: "Ada göre sırala ve kaydet", tw: "依名稱排序並儲存", ko: "이름순 정렬 후 저장", uk: "Сортувати за ім’ям і зберегти"), false);
            menu::item(m, DELETE, "\u{E74D}", t!("Удалить эту коллекцию (файлы останутся)", "Delete this collection (the files stay)", ja: "このコレクションを削除 (ファイルは残ります)", pt: "Excluir esta coleção (os arquivos ficam)", zh: "删除当前集合（原文件保留）", es: "Eliminar esta colección (los archivos quedan)", de: "Diese Sammlung löschen (Dateien bleiben)", fr: "Supprimer cette collection (les fichiers restent)", tr: "Bu koleksiyonu sil (dosyalar kalır)", tw: "刪除目前集合（原檔案保留）", ko: "이 컬렉션 삭제 (파일은 남음)", uk: "Видалити цю колекцію (файли залишаться)"), false);
        }
        menu::track_at(h, m, None).max(0) as usize
    }
}

/// Ctrl+Shift+L and the View menu: open a collection, or manage the one on screen.
pub(crate) fn collections_menu(h: HWND) {
    let (all, dropped) = match collections::list_checked() { Ok(x) => x, Err(e) => return warn(h, &save_error(&e)) };
    dropped_warn(h, dropped);
    let current = ui::collection_name();
    match pick_menu(h, &all, current.as_deref()) {
        id @ 1..=64 => if let Some(c) = all.get(id - 1) { show_collection(h, &c.name); },
        NEW => if let Some(name) = ask_name(h, new_label(), "") {
            match collections::create(&name) {
                Ok(collections::CreateOutcome::Created) => show_collection(h, &name),
                Ok(collections::CreateOutcome::CollectionLimit) => outcome_warn(h, collections::AddOutcome::CollectionLimit),
                Ok(_) => name_taken(h),
                Err(e) => warn(h, &save_error(&e)),
            }
        },
        RENAME => if let Some(old) = current { rename_collection(h, &old); },
        SORT => if let Some(name) = current {
            match collections::sort(&name) { Ok(_) => refresh_collection(h), Err(e) => warn(h, &save_error(&e)) }
        },
        DELETE => if let Some(name) = current {
            let q = tf!("Удалить коллекцию «{}»? Файлы останутся; Ctrl+Z вернёт коллекцию.", "Delete the collection \"{}\"? The files stay; Ctrl+Z brings the collection back.", ja: "コレクション「{}」を削除しますか。ファイルは残り、Ctrl+Z で戻せます。", pt: "Excluir a coleção \"{}\"? Os arquivos ficam; Ctrl+Z traz a coleção de volta.", zh: "删除集合「{}」？原文件保留；按 Ctrl+Z 可以恢复这个集合。", es: "¿Borrar la colección «{}»? Los archivos quedan; Ctrl+Z la devuelve.", de: "Sammlung „{}“ löschen? Die Dateien bleiben; Strg+Z holt die Sammlung zurück.", fr: "Supprimer la collection « {} » ? Les fichiers restent ; Ctrl+Z la ramène.", tr: "\"{}\" koleksiyonu silinsin mi? Dosyalar kalır; Ctrl+Z koleksiyonu geri getirir.", tw: "刪除集合「{}」？原檔案保留；按 Ctrl+Z 可以復原這個集合。", ko: "\"{}\" 컬렉션을 삭제할까요? 파일은 남고 Ctrl+Z로 컬렉션을 되돌릴 수 있습니다.", uk: "Видалити колекцію «{}»? Файли залишаться; Ctrl+Z поверне колекцію.", name);
            if unsafe { MessageBoxW(h, w(&q).as_ptr(), w(collections_label()).as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) } == IDYES {
                let before = collections::list().unwrap_or_default();
                match collections::delete(&name) {
                    Ok((true, backup)) => {
                        crate::undo::record_collections(before, collections::list().unwrap_or_default());
                        if let Some(backup) = backup { backup_warn(h, &backup); }
                        reload_kept(h); // back to the folder behind the collection
                    }
                    Ok((false, _)) => {}
                    Err(e) => warn(h, &save_error(&e)),
                }
            }
        },
        _ => {}
    }
}

/// F7 in a collection (DNR): a new collection, never a folder behind the references.
pub(crate) fn collection_new(h: HWND) {
    if let Some(name) = ask_name(h, new_label(), "") {
        match collections::create(&name) {
            Ok(collections::CreateOutcome::Created) => show_collection(h, &name),
            Ok(collections::CreateOutcome::CollectionLimit) => outcome_warn(h, collections::AddOutcome::CollectionLimit),
            Ok(_) => name_taken(h),
            Err(e) => warn(h, &save_error(&e)),
        }
    }
}

/// F5 in a collection to another collection: references join it, originals stay.
pub(crate) fn collection_add_named(h: HWND, name: &str, paths: &[PathBuf]) {
    match collections::add(name, paths) {
        Ok(out) => {
            outcome_warn(h, out);
            if ui::collection_name().is_some_and(|n| n.eq_ignore_ascii_case(name)) { refresh_collection(h); }
        }
        Err(e) => warn(h, &save_error(&e)),
    }
}

/// F2 in a collection renames the collection, never a file in it.
pub(crate) fn rename_collection(h: HWND, old: &str) {
    let Some(new) = ask_name(h, t!("Переименовать коллекцию", "Rename collection", ja: "コレクションの名前を変更", pt: "Renomear coleção", zh: "重命名集合", es: "Renombrar colección", de: "Sammlung umbenennen", fr: "Renommer la collection", tr: "Koleksiyonu yeniden adlandır", tw: "重新命名集合", ko: "컬렉션 이름 바꾸기", uk: "Перейменувати колекцію"), old) else { return };
    match collections::rename(old, &new) {
        Ok(true) => show_collection(h, &new),
        Ok(false) => name_taken(h),
        Err(e) => warn(h, &save_error(&e)),
    }
}

/// The selection into a collection of the user's choice (or a new one). Originals stay put.
pub(crate) fn collection_add(h: HWND, paths: &[PathBuf]) {
    if paths.is_empty() { return; }
    let (all, dropped) = match collections::list_checked() { Ok(x) => x, Err(e) => return warn(h, &save_error(&e)) };
    dropped_warn(h, dropped);
    let name = match pick_menu(h, &all, None) {
        id @ 1..=64 => match all.get(id - 1) { Some(c) => c.name.clone(), None => return },
        NEW => match ask_name(h, new_label(), "") { Some(name) => name, None => return },
        _ => return,
    };
    match collections::add(&name, paths) {
        Ok(out) => {
            outcome_warn(h, out);
            if ui::collection_name().is_some_and(|n| n.eq_ignore_ascii_case(&name)) { refresh_collection(h); }
        }
        Err(e) => warn(h, &save_error(&e)),
    }
}

/// What cut/paste/new/rename of originals get in a collection: a plain no, nothing changes.
pub(crate) fn collection_readonly(h: HWND) {
    warn(h, t!("В коллекции файлы не перемещают и не переименовывают: здесь только ссылки. Копировать можно, Delete убирает ссылку.", "Files in a collection are not moved or renamed: these are only references. Copy works, Delete removes the reference.", ja: "コレクション内のファイルは移動も名前変更もできません。参照だけです。コピーはでき、Delete で参照を外します。", pt: "Os arquivos de uma coleção não são movidos nem renomeados: são só referências. Copiar funciona, Delete remove a referência.", zh: "集合里只是引用，不移动、不重命名原文件。可以复制，按 Delete 只移除引用。", es: "En una colección los archivos no se mueven ni se renombran: son solo referencias. Copiar funciona, Delete quita la referencia.", de: "In einer Sammlung werden Dateien nicht verschoben oder umbenannt: es sind nur Verweise. Kopieren geht, Entf entfernt den Verweis.", fr: "Dans une collection, les fichiers ne sont ni déplacés ni renommés : ce sont des références. Copier fonctionne, Suppr retire la référence.", tr: "Koleksiyonda dosyalar taşınmaz ve yeniden adlandırılmaz: bunlar yalnızca başvurudur. Kopyalama çalışır, Delete başvuruyu kaldırır.", tw: "集合裡只是引用，不移動、不重新命名原檔案。可以複製，按 Delete 只移除引用。", ko: "컬렉션에서는 파일을 이동하거나 이름을 바꾸지 않습니다. 참조일 뿐입니다. 복사는 되고, Delete는 참조를 제거합니다.", uk: "У колекції файли не переміщують і не перейменовують: це лише посилання. Копіювати можна, Delete прибирає посилання."));
}

/// Delete in a collection: only the references go, then the list is shown again.
pub(crate) fn collection_remove(h: HWND, paths: &[PathBuf]) {
    let Some(name) = ui::collection_name() else { return };
    let before = collections::list().unwrap_or_default();
    match collections::remove_items(&name, paths) {
        Ok((n, backup)) => {
            if n > 0 { crate::undo::record_collections(before, collections::list().unwrap_or_default()); }
            if let Some(backup) = backup { backup_warn(h, &backup); }
            refresh_collection(h);
        }
        Err(e) => warn(h, &save_error(&e)),
    }
}

pub(crate) fn collection_relocate_label() -> &'static str {
    t!("Указать новое место файла…", "Point at the file's new place…", ja: "ファイルの新しい場所を指定…", pt: "Indicar o novo local do arquivo…", zh: "重新定位引用…", es: "Indicar el nuevo sitio del archivo…", de: "Neuen Ort der Datei angeben…", fr: "Indiquer le nouvel emplacement du fichier…", tr: "Dosyanın yeni yerini göster…", tw: "重新定位引用…", ko: "파일의 새 위치 지정…", uk: "Вказати нове місце файла…")
}

/// A reference whose file moved: type or paste where it is now; only the reference changes.
pub(crate) fn collection_relocate(h: HWND, old: &Path) {
    let Some(name) = ui::collection_name() else { return };
    let Some(new) = crate::dnr::ask(h, collection_relocate_label(), &old.display().to_string()) else { return };
    let new = PathBuf::from(new.trim().trim_matches('"'));
    if !new.exists() {
        return warn(h, &tf!("Такого файла нет: {}", "There is no such file: {}", ja: "そのファイルはありません: {}", pt: "Não há esse arquivo: {}", zh: "没有这个文件：{}", es: "No existe ese archivo: {}", de: "Diese Datei gibt es nicht: {}", fr: "Ce fichier n’existe pas : {}", tr: "Böyle bir dosya yok: {}", tw: "沒有這個檔案：{}", ko: "그런 파일이 없습니다: {}", uk: "Такого файла немає: {}", new.display()));
    }
    match collections::relocate(&name, old, &new) {
        Ok(true) => refresh_collection(h),
        Ok(false) => warn(h, t!("Ссылка не изменена: новое место уже есть в коллекции.", "The reference was not changed: the new place is already in the collection.", ja: "参照は変更されませんでした。新しい場所はすでにコレクションにあります。", pt: "A referência não mudou: o novo local já está na coleção.", zh: "引用没有改：新位置已经在集合里了。", es: "La referencia no cambió: el nuevo sitio ya está en la colección.", de: "Der Verweis wurde nicht geändert: der neue Ort ist schon in der Sammlung.", fr: "La référence n’a pas changé : le nouvel emplacement est déjà dans la collection.", tr: "Başvuru değişmedi: yeni yer zaten koleksiyonda.", tw: "引用沒有改：新位置已經在集合裡了。", ko: "참조가 바뀌지 않았습니다. 새 위치가 이미 컬렉션에 있습니다.", uk: "Посилання не змінено: нове місце вже є в колекції.")),
        Err(e) => warn(h, &save_error(&e)),
    }
}
