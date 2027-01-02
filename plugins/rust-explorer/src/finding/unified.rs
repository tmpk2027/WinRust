//! Top search box, one box two engines (own code, after the Everything + AnyTXT split):
//! plain words search file names (the MFT service, the Everything SDK when present, else a
//! walk — all in `mod.rs`/`indexed.rs`); `text:`/`content:`/`全文:`/`anytxt:` searches inside
//! documents (AnyTXT-style, `winrust_common::content`, snippet + line shown in the type
//! column); `all:`/`both:` runs both in one list, names first, content hits appended,
//! duplicates removed. Scope (folder / drive / all drives) applies to both engines.
use super::*;
use std::collections::{HashMap, HashSet};
use winrust_common::content;

thread_local! {
    /// Content-hit notes by lowercase full path, for the type column. UI thread only;
    /// workers send theirs in `SearchStep::notes`.
    static NOTES: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}
pub(super) fn clear_notes() { NOTES.with_borrow_mut(|n| n.clear()); }
pub(super) fn add_notes(notes: Vec<(String, String)>) {
    NOTES.with_borrow_mut(|n| n.extend(notes));
}
pub(crate) fn hit_note(path: &str) -> Option<String> {
    NOTES.with_borrow(|n| n.get(&path.to_lowercase()).cloned())
}

/// `all:<words>` / `both:<words>`: the unified mode. None for any other query.
pub(super) fn strip_all(q: &str) -> Option<String> {
    let t = q.trim_start();
    ["all:", "all\u{ff1a}", "both:", "both\u{ff1a}"].iter().find_map(|p| {
        t.get(..p.len()).filter(|h| h.eq_ignore_ascii_case(p)).map(|_| t[p.len()..].trim().to_string())
    }).filter(|rest| !rest.is_empty())
}

/// The folders a search covers: the folder itself, its drive root, or every drive root.
pub(super) fn roots(scope: SearchScope, dir: &Path) -> Vec<PathBuf> {
    match scope {
        SearchScope::Folder if !this_pc(dir) => vec![dir.to_path_buf()],
        SearchScope::Drive => drive_of(dir).map(|d| vec![PathBuf::from(format!("{d}:\\"))])
            .unwrap_or_else(|| vec![dir.to_path_buf()]),
        _ => ui::drive_inventory().iter().map(|d| PathBuf::from(&d.root)).collect(),
    }
}

fn note_of(hit: &content::Hit) -> String {
    let place = hit.places.first().map(|pl| {
        tf!("строка {} · совпадений {}", "line {} · {} matches", zh: "第 {} 行 · 共 {} 处", tw: "第 {} 行 · 共 {} 處", uk: "рядок {} · збігів {}", pl.line, hit.total)
    });
    let snippet: String = hit.snippet.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut note = match (place, snippet.is_empty()) {
        (Some(p), false) => format!("{p} · {snippet}"),
        (Some(p), true) => p,
        (None, false) => snippet,
        (None, true) => hit.path.clone(),
    };
    if note.chars().count() > 160 { note = note.chars().take(160).collect::<String>() + "…"; }
    note
}

/// `text:` (content only) or `all:` (names + content) search, streamed into the list.
/// `body` is the query without its prefix; an explicit `path:`/`site:` in it wins over scope.
pub(super) fn start(h: HWND, q: &str, body: String, all: bool, scope: SearchScope, dir: PathBuf, where_: String) {
    prepare_search_list(h, q, Vec::new(), &where_, "", true);
    let era = wm::LISTING.current();
    let request = wm::NETWORK_NAV.current();
    let hw = h as isize;
    let q = q.to_string();
    std::thread::spawn(move || {
        let alive = || wm::LISTING.is_live(era) && wm::NETWORK_NAV.is_live(request);
        let send = std::sync::Arc::new(move |rows: Vec<Row>, notes: Vec<(String, String)>, done: bool, note: String| {
            if wm::LISTING.is_live(era) && wm::NETWORK_NAV.is_live(request) {
                let _ = wm::SEARCH.post(hw, SearchStep { era, q: q.clone(), where_: where_.clone(), rows, notes, done, cut: false, flipped: false, replace: false, note });
            }
        });
        const MOST: usize = 2000;
        let seen = std::sync::Arc::new(std::sync::Mutex::new(HashSet::<String>::new()));
        let cut = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut incomplete = false; // the Everything SDK answered, but left hits out: say so
        let roots = roots(scope, &dir);
        // one deduped, capped stream for both halves; batches go out as they are found
        let emit = |rows: Vec<Row>, notes: Vec<(String, String)>| {
            let mut seen = seen.lock().unwrap_or_else(|e| e.into_inner());
            let (mut keep, mut keep_notes) = (Vec::new(), Vec::new());
            for (i, r) in rows.into_iter().enumerate() {
                if seen.len() >= MOST { cut.store(true, Relaxed); break; }
                if seen.insert(r.name.to_lowercase()) {
                    keep.push(r);
                    if let Some(n) = notes.get(i) { keep_notes.push(n.clone()); }
                }
            }
            drop(seen);
            if !keep.is_empty() { send(keep, keep_notes, false, String::new()); }
        };
        if all {
            // the Everything half: the MFT service per drive, the Everything SDK, else a walk
            // folder scope must stay in the folder: the per-drive service would search the
            // whole drive, so only Drive/All scope asks it
            let drives: Vec<char> = if scope == SearchScope::Folder { Vec::new() } else { roots.iter().filter_map(|r| drive_of(r)).collect() };
            let named = if drives.is_empty() { None } else { indexed::query_pipes(&drives, &body) };
            match named {
                Some(hits) => emit(hits.rows, Vec::new()),
                None => match indexed::everything_hits(&roots, &body, MOST) {
                    Some((rows, complete)) if complete || !rows.is_empty() => { incomplete = !complete; emit(rows, Vec::new()); }
                    _ => for root in &roots {
                        if !alive() || seen.lock().unwrap_or_else(|e| e.into_inner()).len() >= MOST { break; }
                        // streamed: the first hits paint while the walk is still deep in the tree
                        let (fallback, walked_cut, flipped) = walk_local_search(root, &body, MOST, None, || !alive(), |batch| emit(batch, Vec::new()));
                        if walked_cut { cut.store(true, Relaxed); }
                        if flipped { emit(fallback, Vec::new()); }
                    },
                },
            }
        }
        // the AnyTXT half: read the documents themselves, hits stream in as they are found
        let parsed = content::parse_plain(&body);
        let explicit = parsed.as_ref().and_then(|query| query.folder.clone());
        let mut no_service = false;
        let mut bad_query = parsed.is_none();
        let cover: Vec<PathBuf> = match &explicit {
            Some(folder) => vec![PathBuf::from(folder)],
            None => roots,
        };
        for root in &cover {
            if !alive() || seen.lock().unwrap_or_else(|e| e.into_inner()).len() >= MOST { break; }
            let query = if explicit.is_some() {
                content::parse_plain(&body)
            } else {
                content::parse_plain(&format!("{body} path:\"{}\"", root.display()))
            };
            let Some(query) = query else { bad_query = true; break };
            bad_query = false;
            // `found` receives the whole ordered prefix each time: only the new tail is work,
            // re-scanning it made a 100-hit search do ~5000 lowercase+lock rounds
            let delivered = std::sync::atomic::AtomicUsize::new(0);
            let found = |hits: &[content::Hit]| {
                let from = delivered.swap(hits.len(), Relaxed).min(hits.len());
                let (mut rows, mut notes) = (Vec::new(), Vec::new());
                for hit in &hits[from..] {
                    let m = fs::metadata(&hit.path).ok();
                    rows.push(row(hit.path.clone(), m.as_ref()));
                    notes.push((hit.path.to_lowercase(), note_of(hit)));
                }
                if !rows.is_empty() { emit(rows, notes); }
            };
            if content::search_hits(&query, alive, found).is_none() { no_service = true; }
        }
        let sent = seen.lock().unwrap_or_else(|e| e.into_inner()).len();
        let mut note = if bad_query {
            t!(", введите текст для поиска в файлах", ", type the text to find inside files", zh: "，输入要在文件中查找的文字", tw: "，輸入要在檔案中尋找的文字", uk: ", введіть текст для пошуку у файлах").to_string()
        } else if no_service && sent == 0 {
            t!(", служба поиска не отвечает: поиск по содержимому недоступен", ", the search service does not answer: content search unavailable", zh: "，搜索服务无响应：全文搜索不可用", tw: "，搜尋服務沒有回應：全文搜尋不可用", uk: ", служба пошуку не відповідає: пошук за вмістом недоступний").to_string()
        } else if no_service {
            t!(", часть дисков без службы поиска: содержимое там не искалось", ", some drives have no search service: their contents were not searched", zh: "，部分驱动器无搜索服务：那里没搜全文", tw: "，部分磁碟機無搜尋服務：那裡沒搜全文", uk: ", частина дисків без служби пошуку: вміст там не шукався").to_string()
        } else {
            String::new()
        };
        if incomplete && !bad_query {
            note += t!(", Everything показал не всё", ", Everything did not show everything", zh: "，Everything 结果不完整", tw: "，Everything 結果不完整", uk: ", Everything показав не все");
        }
        if cut.load(Relaxed) {
            note += t!(", остановлено: уточните запрос", ", stopped early: narrow the search", zh: "，已提前停止：请缩小搜索范围", tw: "，已提前停止：請縮小搜尋範圍", uk: ", зупинено: уточніть запит");
        }
        send(Vec::new(), Vec::new(), true, note);
    });
}


#[cfg(test)]
mod tests {
    use super::strip_all;
    #[test]
    fn all_prefix_is_the_unified_mode_only() {
        assert_eq!(strip_all("all: report").as_deref(), Some("report"));
        assert_eq!(strip_all("BOTH:report").as_deref(), Some("report"));
        assert_eq!(strip_all("all:"), None);
        assert_eq!(strip_all("all\u{ff1a}report").as_deref(), Some("report"), "full-width colon");
        assert_eq!(strip_all("BOTH\u{ff1a} report").as_deref(), Some("report"));
        assert_eq!(strip_all("report"), None);
        assert_eq!(strip_all("text:report"), None);
    }
}
