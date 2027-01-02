//! One search box, two engines (own code, after the Everything + AnyTXT split):
//! plain words search file names instantly through the MFT/USN service (Everything-style syntax
//! included); `text:`/`content:` searches inside documents (AnyTXT-style: AND/OR/NOT, quoted
//! phrases, a preview snippet per hit); `all:`/`both:` runs both in one list — names first at
//! once, content hits appended as they are found, duplicates removed. Every worker is spawned
//! fallibly and every lock recovers from poison, so a failed thread or a panicked helper can
//! never take the card (or the process) down with it.
use crate::*;
use std::sync::atomic::Ordering::SeqCst;

/// `all:<words>` / `both:<words>`: the unified mode. None for any other query.
pub(crate) fn strip_all(q: &str) -> Option<String> {
    let t = q.trim_start();
    ["all:", "all\u{ff1a}", "both:", "both\u{ff1a}"].iter().find_map(|p| {
        t.get(..p.len()).filter(|h| h.eq_ignore_ascii_case(p)).map(|_| t[p.len()..].trim().to_string())
    }).filter(|rest| !rest.is_empty())
}

/// Filename results for `q` (pins, apps, instant rows, mod rows, then files): the Everything half.
pub(crate) fn name_results(q: &str, mods: &[winrust_common::mods::Mod], scripts: &Vec<Option<std::sync::Arc<script::Script>>>) -> Vec<String> {
    let report = winrust_common::search::ask_all_report(q);
    let mut found = report.paths;
    let pins = winrust_common::search::pins();
    let n = found.iter().take_while(|p| winrust_common::search::is_pinned(&pins, p)).count();
    let mut res: Vec<String> = found.drain(..n).collect();
    let catalog = winrust_common::apps::catalog();
    winrust_common::apps::drop_gone(&mut found);
    let apps = winrust_common::usage::with(|used| winrust_common::apps::app_rows_by(&mut found, &catalog, q, |n| used.get(n).copied().unwrap_or(0)));
    let (pinned_apps, apps): (Vec<String>, Vec<String>) = apps.into_iter().partition(|p| winrust_common::search::is_pinned(&pins, p));
    res.extend(pinned_apps);
    res.extend(apps);
    res.extend(quick::answers(q, mods, winrust_common::proc::list));
    res.extend(mods_rt::search_rows(q, scripts));
    res.extend(found);
    // scope, said out loud: drives no service answered for were not searched (no walk stands
    // in), and a cut reply left hits out. Without this the list fakes completeness.
    if !report.unsearched.is_empty() || report.more > 0 {
        let drives = report.unsearched.iter().map(|d| format!("{d}:")).collect::<Vec<_>>().join(" ");
        let title = match (report.unsearched.is_empty(), report.more) {
            (false, 0) => winrust_common::tf!("Не все диски искались: {}", "Not every drive was searched: {}", ja: "検索されていないドライブ: {}", pt: "Nem todas as unidades foram pesquisadas: {}", zh: "不是所有盘都搜了：{}", es: "No se buscaron todas las unidades: {}", de: "Nicht jedes Laufwerk wurde durchsucht: {}", fr: "Tous les lecteurs n’ont pas été cherchés : {}", tr: "Her sürücü aranmadı: {}", tw: "不是所有磁碟機都搜了：{}", ko: "모든 드라이브가 검색되지는 않았습니다: {}", uk: "Не всі диски шукалися: {}", drives),
            (true, n) => winrust_common::tf!("И ещё {} не показано", "And {} more not shown", ja: "ほか {} 件は未表示", pt: "E mais {} não mostrados", zh: "另有 {} 个没显示", es: "Y {} más sin mostrar", de: "Und {} weitere nicht gezeigt", fr: "Et {} de plus non affichés", tr: "Ve {} tane daha gösterilmedi", tw: "另有 {} 個沒顯示", ko: "{}개 더 표시되지 않음", uk: "І ще {} не показано", n),
            (false, n) => winrust_common::tf!("Не все диски искались: {}; и ещё {} не показано", "Not every drive was searched: {}; and {} more not shown", ja: "検索されていないドライブ: {}、ほか {} 件は未表示", pt: "Nem todas as unidades foram pesquisadas: {}; e mais {} não mostrados", zh: "不是所有盘都搜了：{}；另有 {} 个没显示", es: "No se buscaron todas las unidades: {}; y {} más sin mostrar", de: "Nicht jedes Laufwerk wurde durchsucht: {}; und {} weitere nicht gezeigt", fr: "Tous les lecteurs n’ont pas été cherchés : {} ; et {} de plus non affichés", tr: "Her sürücü aranmadı: {}; ve {} tane daha gösterilmedi", tw: "不是所有磁碟機都搜了：{}；另有 {} 個沒顯示", ko: "모든 드라이브가 검색되지는 않았습니다: {}; {}개 더 표시되지 않음", uk: "Не всі диски шукалися: {}; і ще {} не показано", drives, n),
        };
        res.push(hint(&title));
    }
    res
}

/// Posts `res` as the answer to query `seq`, unless the user has typed past it.
pub(crate) fn post_answer(hw: isize, seq: u64, res: Vec<String>) {
    post_hits(hw, seq, res, Vec::new())
}

/// `post_answer` with the content hits behind the rows, for the preview window.
pub(crate) fn post_hits(hw: isize, seq: u64, res: Vec<String>, hits: Vec<content::Hit>) {
    if QUERY_SEQ.load(SeqCst) == seq {
        *ANSWER.lock().unwrap_or_else(|e| e.into_inner()) = Some((seq, res, hits));
        unsafe { PostMessageW(hw as HWND, WM_RESULTS, 0, 0) };
    }
}

/// Spawns a search worker; a spawn failure answers with `fallback` instead of panicking the card.
pub(crate) fn spawn_search(hw: isize, seq: u64, fallback: Vec<String>, work: impl FnOnce() + Send + 'static) {
    if std::thread::Builder::new().name("rs-search".into()).spawn(work).is_err() {
        post_answer(hw, seq, fallback);
    }
}

fn hint(title: &str) -> String {
    quick::row(title, r"text:words ext:pdf path:C:\folder · all:words · F3 next place", "\u{E721}", "")
}

/// A content hit as a row: file name, where in the file it is, the snippet, Enter opens it.
/// The full place list (line/column/paragraph/context) is in the preview window beside the card.
fn content_row(hit: &content::Hit) -> String {
    let name = hit.path.rsplit('\\').next().unwrap_or(&hit.path);
    let place = hit.places.first().map(|pl| {
        winrust_common::tf!("строка {} · совпадений {}", "line {} · {} matches", zh: "第 {} 行 · 共 {} 处", tw: "第 {} 行 · 共 {} 處", uk: "рядок {} · збігів {}", pl.line, hit.total)
    });
    let sub = match (place, hit.snippet.is_empty()) {
        (Some(place), false) => format!("{place}  ·  {}  ·  {}", hit.snippet, hit.path),
        (Some(place), true) => format!("{place}  ·  {}", hit.path),
        (None, false) => format!("{}  ·  {}", hit.snippet, hit.path),
        (None, true) => hit.path.clone(),
    };
    quick::row(name, &sub, "\u{E721}", &format!("file:{}", hit.path))
}

/// Content rows appended under `base`, skipping files the name search already listed.
fn merged(base: &[String], hits: &[content::Hit]) -> Vec<String> {
    let mut out = base.to_vec();
    for hit in hits {
        if !base.iter().any(|p| p.eq_ignore_ascii_case(&hit.path)) {
            out.push(content_row(hit));
        }
    }
    out
}

/// `text:<words>`: content only, hits stream in as they are found.
pub(crate) unsafe fn search_content(h: HWND, seq: u64, q: String) {
    let Some(query) = content::parse(&q) else {
        return apply_results(h, vec![hint(winrust_common::t!("Введите текст для поиска в файлах", "Type the text to find inside files", ja: "ファイル内で探すテキストを入力", pt: "Digite o texto a procurar nos arquivos", zh: "输入要在文件中查找的文字", es: "Escribe el texto que buscar en los archivos", de: "Text eingeben, der in Dateien gesucht wird", fr: "Saisissez le texte à chercher dans les fichiers", tr: "Dosyaların içinde aranacak metni yazın", tw: "輸入要在檔案中尋找的文字", ko: "파일에서 찾을 텍스트를 입력하세요", uk: "Введіть текст для пошуку у файлах"))]);
    };
    apply_results(h, vec![hint(reading())]);
    let hw = h as isize;
    spawn_search(hw, seq, vec![hint(no_service())], move || {
        let (res, hits) = run_content(&query, hw, seq, &[]);
        post_hits(hw, seq, res, hits);
    });
}

/// `all:<words>`: names at once, then content hits appended under them.
pub(crate) unsafe fn search_all(h: HWND, seq: u64, plain: String, mods: Vec<winrust_common::mods::Mod>, scripts: Vec<Option<std::sync::Arc<script::Script>>>) {
    let hw = h as isize;
    spawn_search(hw, seq, vec![], move || {
        let base = name_results(&plain, &mods, &scripts);
        post_answer(hw, seq, base.clone());
        if QUERY_SEQ.load(SeqCst) != seq {
            return;
        }
        let Some(query) = content::parse_plain(&plain) else { return };
        let (res, hits) = run_content(&query, hw, seq, &base);
        // an empty content answer keeps the name results; only real hits replace the list
        if res.len() > base.len() {
            post_hits(hw, seq, res, hits);
        }
    });
}

fn reading() -> &'static str {
    winrust_common::t!("Читаю файлы…", "Reading files…", ja: "ファイルを読み取り中…", pt: "Lendo arquivos…", zh: "正在读取文件…", es: "Leyendo archivos…", de: "Dateien werden gelesen…", fr: "Lecture des fichiers…", tr: "Dosyalar okunuyor…", tw: "正在讀取檔案…", ko: "파일을 읽는 중…", uk: "Читаю файли…")
}

fn no_service() -> &'static str {
    winrust_common::t!("Служба поиска не отвечает", "The search service does not answer", ja: "検索サービスが応答しません", pt: "O serviço de busca não responde", zh: "搜索服务无响应", es: "El servicio de búsqueda no responde", de: "Der Suchdienst antwortet nicht", fr: "Le service de recherche ne répond pas", tr: "Arama hizmeti yanıt vermiyor", tw: "搜尋服務沒有回應", ko: "검색 서비스가 응답하지 않습니다", uk: "Служба пошуку не відповідає")
}

/// Runs the content engine, streaming merged rows; the final list (or a plain-language row)
/// with every hit behind it, duplicates of name rows included (the preview still opens).
fn run_content(query: &content::Query, hw: isize, seq: u64, base: &[String]) -> (Vec<String>, Vec<content::Hit>) {
    let base_owned = base.to_vec();
    let found = move |hits: &[content::Hit]| post_hits(hw, seq, merged(&base_owned, hits), hits.to_vec());
    match content::search_hits(query, || QUERY_SEQ.load(SeqCst) == seq, found) {
        Some(hits) if !hits.is_empty() => (merged(base, &hits), hits),
        Some(_) if base.is_empty() => (vec![hint(winrust_common::t!("Ничего не найдено", "Nothing found", ja: "見つかりません", pt: "Nada encontrado", zh: "未找到任何内容", es: "No se encontró nada", de: "Nichts gefunden", fr: "Aucun résultat", tr: "Hiçbir şey bulunamadı", tw: "找不到任何內容", ko: "결과 없음", uk: "Нічого не знайдено"))], vec![]),
        Some(_) => (base.to_vec(), vec![]),
        None if base.is_empty() => (vec![hint(no_service())], vec![]),
        // name results alone would fake a complete all: search: say the content half never ran
        None => {
            let mut out = base.to_vec();
            out.push(hint(no_service()));
            (out, vec![])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn content_hits_merge_under_names_without_duplicates() {
        let base = vec![r"C:\docs\a.txt".to_string()];
        let hits = vec![
            content::Hit { path: r"c:\DOCS\a.txt".into(), snippet: "same".into(), places: vec![], total: 1 },
            content::Hit {
                path: r"C:\docs\b.txt".into(),
                snippet: "needle here".into(),
                places: vec![content::Place { line: 12, col: 3, para: 4, offset: 200, term: "needle".into(), context: vec![(12, "needle here".into())] }],
                total: 3,
            },
        ];
        let out = merged(&base, &hits);
        assert_eq!(out.len(), 2);
        let (title, sub, _, act) = quick::split(&out[1]).unwrap();
        assert_eq!(title, "b.txt");
        assert!(sub.contains("needle here") && sub.contains("12"), "{sub}");
        assert_eq!(act, r"file:C:\docs\b.txt");
    }
}
