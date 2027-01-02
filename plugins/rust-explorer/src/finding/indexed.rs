//! rust-explorer: searches answered by the rust-search service (plugins/rust-search), which knows every file name on its drives.
//! All of this runs on workers: the service can be busy and a disk asleep.

use super::local::flip_layout;
use super::matching::{has_wildcards, matcher};
use super::scope::in_recycle_bin;
use super::*;
use std::collections::HashSet;
use winrust_common::search;

/// Hits on whole drives. `more`: what to say about those that were left out.
pub(super) struct Hits { pub(super) rows: Vec<Row>, pub(super) more: String }

/// Asks the services of `drives`; None = there is none. Drives no service answered for are
/// named in `more` (their files were not searched; no walk stands in for a whole drive),
/// and the services' cut counts add up instead of the last one winning.
pub(super) fn query_pipes(drives: &[char], q: &str) -> Option<Hits> {
    let mut hits = Hits { rows: vec![], more: String::new() };
    let mut indexed = false;
    let mut unsearched: Vec<char> = Vec::new();
    let mut more = 0usize;
    // Ask the service to drop the Recycle Bin itself (one exclusion line after the query, common/src/search.rs `request`),
    // so deleted files cannot fill its 100-row cut. A service from before exclusions returns nothing for such a request:
    // ask the plain query then and filter here.
    let request = format!("{q}\n\\$Recycle.Bin");
    for &d in drives {
        let ask = |q: &str| search::ask(d, q).and_then(Result::ok);
        let reply = match ask(&request) {
            Some(r) if !r.trim().is_empty() => r,
            Some(_) => match ask(q) { Some(r) => r, None => { unsearched.push(d); continue } },
            None => { unsearched.push(d); continue }
        };
        indexed = true;
        for line in reply.lines() {
            if let Some(n) = line.strip_prefix("... ").and_then(|r| r.split_whitespace().next()).and_then(|n| n.parse::<usize>().ok()) {
                more += n;
                continue;
            }
            if in_recycle_bin(line) { continue; }
            let m = fs::metadata(line).ok();
            hits.rows.push(row(line.to_string(), m.as_ref()));
        }
    }
    if more > 0 {
        hits.more += &tf!(", и ещё {} не показано: уточните запрос", ", and {} more not shown: narrow the search", ja: "、ほか {} 件は未表示です。検索を絞ってください", pt: ", e mais {} não mostrados: refine a pesquisa", zh: "，另有 {} 个没显示：请缩小搜索范围", es: ", y {} más sin mostrar: acota la búsqueda", de: ", und {} weitere nicht gezeigt: Suche eingrenzen", fr: ", et {} de plus non affichés : précisez la recherche", tr: ", ve {} tane daha gösterilmedi: aramayı daraltın", tw: "，另有 {} 個沒顯示：請縮小搜尋範圍", ko: ", {}개 더 표시되지 않음: 검색을 좁히세요", uk: ", і ще {} не показано: уточніть запит", more);
    }
    if indexed && !unsearched.is_empty() {
        let list = unsearched.iter().map(|d| format!("{d}:")).collect::<Vec<_>>().join(" ");
        hits.more += &tf!(", диски без службы поиска не искались: {}", ", drives with no search service were not searched: {}", ja: "、検索サービスの無いドライブは検索されていません: {}", pt: ", unidades sem serviço de busca não foram pesquisadas: {}", zh: "，没有搜索服务的盘没搜：{}", es: ", las unidades sin servicio de búsqueda no se buscaron: {}", de: ", Laufwerke ohne Suchdienst wurden nicht durchsucht: {}", fr: ", les lecteurs sans service de recherche n’ont pas été cherchés : {}", tr: ", arama hizmeti olmayan sürücüler aranmadı: {}", tw: "，沒有搜尋服務的磁碟機沒搜：{}", ko: ", 검색 서비스가 없는 드라이브는 검색되지 않았습니다: {}", uk: ", диски без служби пошуку не шукалися: {}", list);
    }
    indexed.then_some(hits)
}

/// The longest piece of `q` without wildcards: every name that matches `q` has it.
fn literal(q: &str) -> &str { q.split(['*', '?']).max_by_key(|p| p.len()).unwrap_or("") }

/// What the index knows below `dir`, long before a walk gets there: hands over at most `max_hits` rows and returns their paths in
/// lowercase, and the result `walk_local_search` would have if no walk is needed. It is when there is no service or an older one,
/// which has a file with several names (hard links) under one of them only.
pub(super) fn search_folder(dir: &Path, q: &str, max_hits: usize, cancelled: impl Fn() -> bool, mut on_batch: impl FnMut(Vec<Row>)) -> (HashSet<String>, Option<(Vec<Row>, bool, bool)>) {
    let mut given = HashSet::new();
    let q = q.to_lowercase();
    let (paths, all) = matches_in(dir, &q).unwrap_or_default();
    for some in paths.chunks(64) {
        if cancelled() { return (given, Some((vec![], false, false))); }
        if given.len() == max_hits { break; }
        // what is gone or may not be read is no hit: the service sees more than the user
        let rows: Vec<Row> = some.iter().filter_map(|p| hit(p)).take(max_hits - given.len()).collect();
        given.extend(rows.iter().map(|r| r.name.to_lowercase()));
        if !rows.is_empty() { on_batch(rows); }
    }
    let cut = given.len() == max_hits;
    let end = if cut || (all && !given.is_empty()) { Some((vec![], cut, false)) } else if all { other_layout(dir, &q, max_hits) } else { None };
    (given, end)
}

/// Nothing is named `q`: the hits of the same keys in the other keyboard layout. None: the index cannot tell.
fn other_layout(dir: &Path, q: &str, max_hits: usize) -> Option<(Vec<Row>, bool, bool)> {
    let other = flip_layout(q);
    if has_wildcards(q) || other == q { return Some((vec![], false, false)); }
    let (paths, true) = matches_in(dir, &other)? else { return None };
    let rows: Vec<Row> = paths.iter().filter_map(|p| hit(p)).take(max_hits).collect();
    let (cut, flipped) = (rows.len() == max_hits, !rows.is_empty());
    Some((rows, cut, flipped))
}

/// Paths below `dir` whose name matches `q`, the nearest first, as a walk finds them, and whether these are all.
/// None: the index cannot tell.
fn matches_in(dir: &Path, q: &str) -> Option<(Vec<String>, bool)> {
    drive_of(dir)?;
    let shown = dir.to_str()?;
    // the index has every file under its real path only: not below a link, a short name or a drive made by subst
    if !same_path(fs::canonicalize(dir).ok()?.to_str()?.strip_prefix(r"\\?\")?, shown) { return None; }
    let (mut paths, all) = search::names_in(shown, literal(q))?;
    let mut matches = matcher(q);
    paths.retain(|p| !in_recycle_bin(p) && p.rsplit('\\').next().is_some_and(&mut matches));
    paths.sort_by_cached_key(|p| (p.matches('\\').count(), p.to_lowercase()));
    Some((paths, all))
}

fn hit(path: &str) -> Option<Row> {
    let m = fs::symlink_metadata(path).ok()?; // of a link itself, as a walk sees it
    let mut r = row(path.to_string(), Some(&m));
    r.dir = m.file_attributes() & 0x10 != 0; // FILE_ATTRIBUTE_DIRECTORY
    if r.dir { r.size = SIZE_UNKNOWN; }
    Some(r)
}

#[cfg(test)]
#[test]
fn every_match_has_the_literal_part() {
    assert_eq!(literal("my report"), "my report");
    assert_eq!(literal("*.jpeg"), ".jpeg");
    assert_eq!(literal("a*report?.txt"), "report");
    assert_eq!(literal("*"), "");
    assert!(matcher("*.txt")("A.TXT") && !matcher("*.txt")("a.txt.bak"));
    assert!(matcher("y r")("My Report") && !matcher("y r")("myreport"));
}

/// The Everything SDK (when its DLL sits beside the exe and Everything is running) as another
/// name engine: hits under `roots` only, at most `max`, and whether nothing was left out.
/// None: no SDK / no answer — the MFT service and the walk remain the engines then.
pub(super) fn everything_hits(roots: &[PathBuf], q: &str, max: usize) -> Option<(Vec<Row>, bool)> {
    let res = crate::everything::query(q, (max as u32).saturating_mul(4).max(2000), true, 1)?;
    let complete = res.total as usize <= res.items.len();
    let mut rows = Vec::new();
    for (path, size) in res.items {
        let shown = path.to_string_lossy().into_owned();
        if in_recycle_bin(&shown) || !under_roots(&shown, roots) { continue; }
        let m = fs::metadata(&path).ok();
        let mut r = row(shown, m.as_ref());
        r.dir = m.as_ref().is_some_and(|m| m.is_dir());
        if !r.dir { if let Some(size) = size { r.size = size; } }
        rows.push(r);
        if rows.len() >= max { break; }
    }
    Some((rows, complete))
}

fn under_roots(path: &str, roots: &[PathBuf]) -> bool {
    let path = path.to_lowercase();
    roots.iter().any(|r| {
        let root = r.to_string_lossy().to_lowercase();
        let root = root.trim_end_matches('\\');
        path == root || path.strip_prefix(root).is_some_and(|rest| rest.starts_with('\\'))
    })
}

#[cfg(test)]
#[test]
fn everything_hits_stay_under_their_roots() {
    let roots = vec![PathBuf::from(r"C:\Docs"), PathBuf::from(r"D:\")];
    assert!(under_roots(r"c:\docs\a.txt", &roots));
    assert!(under_roots(r"D:\x\y.txt", &roots));
    assert!(!under_roots(r"C:\Docs2\a.txt", &roots));
    assert!(!under_roots(r"E:\a.txt", &roots));
}
