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
    let all = match collections::list() { Ok(all) => all, Err(e) => return warn(h, &save_error(&e)) };
    let current = ui::collection_name();
    match pick_menu(h, &all, current.as_deref()) {
        id @ 1..=64 => if let Some(c) = all.get(id - 1) { show_collection(h, &c.name); },
        NEW => if let Some(name) = ask_name(h, new_label(), "") {
            match collections::create(&name) {
                Ok(true) => show_collection(h, &name),
                Ok(false) => name_taken(h),
                Err(e) => warn(h, &save_error(&e)),
            }
        },
        RENAME => if let Some(old) = current { rename_collection(h, &old); },
        SORT => if let Some(name) = current {
            match collections::sort(&name) { Ok(_) => refresh_collection(h), Err(e) => warn(h, &save_error(&e)) }
        },
        DELETE => if let Some(name) = current {
            match collections::delete(&name) {
                Ok(_) => reload_kept(h), // back to the folder behind the collection
                Err(e) => warn(h, &save_error(&e)),
            }
        },
        _ => {}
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
    let all = match collections::list() { Ok(all) => all, Err(e) => return warn(h, &save_error(&e)) };
    let name = match pick_menu(h, &all, None) {
        id @ 1..=64 => match all.get(id - 1) { Some(c) => c.name.clone(), None => return },
        NEW => match ask_name(h, new_label(), "") { Some(name) => name, None => return },
        _ => return,
    };
    match collections::add(&name, paths) {
        Ok(Some(_)) => if ui::collection_name().is_some_and(|n| n.eq_ignore_ascii_case(&name)) { refresh_collection(h); },
        Ok(None) => name_taken(h),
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
    match collections::remove_items(&name, paths) {
        Ok(_) => refresh_collection(h),
        Err(e) => warn(h, &save_error(&e)),
    }
}
