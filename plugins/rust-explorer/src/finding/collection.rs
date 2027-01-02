//! A virtual collection on screen (collections.rs): shown the way search hits are, full paths
//! in the rows, missing references kept and counted in the title. Originals are never touched here.

use super::*;

pub(super) fn title(q: &str, n: usize, where_: &str) -> Option<String> {
    let name = q.strip_prefix(ui::COLLECTION)?;
        // `where_` carries the missing count: gone references stay listed, marked by the title
        Some(if where_.is_empty() {
            tf!("Коллекция «{}» ({})", "Collection \"{}\" ({})", ja: "コレクション「{}」({})", pt: "Coleção \"{}\" ({})", zh: "集合「{}」（{} 项）", es: "Colección \"{}\" ({})", de: "Sammlung \"{}\" ({})", fr: "Collection \"{}\" ({})", tr: "Koleksiyon \"{}\" ({})", tw: "集合「{}」（{} 個項目）", ko: "컬렉션 \"{}\" ({})", uk: "Колекція «{}» ({})", name, n)
        } else {
            tf!("Коллекция «{}» ({}; {} уже нет)", "Collection \"{}\" ({}; {} missing)", ja: "コレクション「{}」({}; {} 件見つかりません)", pt: "Coleção \"{}\" ({}; {} em falta)", zh: "集合「{}」（{} 项；{} 项已失效）", es: "Colección \"{}\" ({}; faltan {})", de: "Sammlung \"{}\" ({}; {} fehlen)", fr: "Collection \"{}\" ({} ; {} manquants)", tr: "Koleksiyon \"{}\" ({}; {} eksik)", tw: "集合「{}」（{} 個項目；{} 個已失效）", ko: "컬렉션 \"{}\" ({}; {}개 없음)", uk: "Колекція «{}» ({}; {} вже немає)", name, n, where_)
        })
}

/// Shows a virtual collection in this tab, the way search hits are shown: rows carry full
/// paths, the folder behind stays. Missing references stay listed (the title counts them);
/// only removing them from the collection takes them off, the originals are never touched.
pub(crate) fn show_collection(h: HWND, name: &str) {
    let items = match crate::collections::items(name) {
        Ok(Some(items)) => items,
        Ok(None) => return warn(h, &tf!("Коллекции «{}» больше нет.", "The collection \"{}\" no longer exists.", ja: "コレクション「{}」はもうありません。", pt: "A coleção \"{}\" já não existe.", zh: "集合「{}」已经不存在了。", es: "La colección \"{}\" ya no existe.", de: "Die Sammlung \"{}\" gibt es nicht mehr.", fr: "La collection \"{}\" n’existe plus.", tr: "\"{}\" koleksiyonu artık yok.", tw: "集合「{}」已經不存在了。", ko: "\"{}\" 컬렉션이 더 이상 없습니다.", uk: "Колекції «{}» більше немає.", name)),
        Err(e) => return warn(h, &tf!("Не удалось прочитать коллекции: {}", "Couldn't read the collections: {}", ja: "コレクションを読み込めませんでした: {}", pt: "Não foi possível ler as coleções: {}", zh: "无法读取集合：{}", es: "No se pudieron leer las colecciones: {}", de: "Sammlungen konnten nicht gelesen werden: {}", fr: "Impossible de lire les collections : {}", tr: "Koleksiyonlar okunamadı: {}", tw: "無法讀取集合：{}", ko: "컬렉션을 읽을 수 없습니다: {}", uk: "Не вдалося прочитати колекції: {}", e)),
    };
    if in_zip() || sh::is_portable(&cur_dir()) { load(h, THIS_PC.into()); } // there every row is taken for a part of the archive or phone
    // Rows first, state after: checking each reference here froze the window on an offline
    // drive or a dead share. Unknown rows (no time yet) draw greyed as "not checked yet";
    // a worker fills in size/time or leaves a missing reference greyed, counted in the title.
    let unknown = |p: &PathBuf| Row { display_date: None, name: p.to_string_lossy().into_owned(), dir: false,
        size: 0, time: 0, icon: -1, thumb: -2, hdr: false, grp: -1 };
    let q = format!("{}{name}", ui::COLLECTION);
    prepare_search_list(h, &q, items.iter().map(unknown).collect(), "", "", true);
    ui::place_edit(ST.with_borrow(|st| st.tab));
    ui::nav_dirty();
    let era = wm::LISTING.current();
    let hw = h as isize;
    std::thread::spawn(move || {
        let mut missing = 0usize;
        let rows: Vec<Row> = items.into_iter().map(|p| {
            if !wm::LISTING.is_live(era) { return unknown(&p); }
            match fs::metadata(&p) {
                Ok(m) => Row { display_date: None, name: p.to_string_lossy().into_owned(), dir: m.is_dir(),
                    size: if m.is_dir() { SIZE_UNKNOWN } else { m.len() }, time: m.last_write_time(), icon: -1, thumb: -2, hdr: false, grp: -1 },
                Err(_) => { missing += 1; unknown(&p) }
            }
        }).collect();
        if wm::LISTING.is_live(era) {
            let where_ = if missing == 0 { String::new() } else { missing.to_string() };
            let _ = wm::SEARCH.post(hw, SearchStep { era, q, where_, rows, notes: Vec::new(),
                note: String::new(), done: true, cut: false, flipped: false, replace: true });
        }
    });
}

/// The collection on screen again (after references were removed or it was renamed/sorted).
pub(crate) fn refresh_collection(h: HWND) {
    if let Some(name) = ui::collection_name() { show_collection(h, &name); }
}
