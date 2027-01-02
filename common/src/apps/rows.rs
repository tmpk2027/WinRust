//! Joining the catalogs and picking the app rows for a query.
use super::*;

/// Joins the Start Menu shortcuts and the Apps folder entries into one list of apps: an Apps folder entry with the name
/// of a shortcut is left out (the shortcut stays: it can be shown in its folder and run as administrator), and so is
/// anything that is no app (documents, web links) or an uninstaller.
pub fn join(shortcuts: impl IntoIterator<Item = String>, folder: impl IntoIterator<Item = (String, String)>) -> Vec<App> {
    let mut v: Vec<App> = shortcuts.into_iter().filter(|p| is_start_menu_app(p)).map(App::shortcut).collect();
    // one row per app however named: Calculator.lnk and the Apps folder's 计算器 are one
    let mut names: std::collections::HashSet<String> = v.iter().map(|a| canonical_key(&a.name)).collect();
    for (name, id) in folder {
        if is_app_id(&id) && names.insert(canonical_key(&name)) {
            v.push(App::new(name, id));
        }
    }
    v.retain(|a| !is_uninstall_entry(&a.lower));
    v
}

/// The app rows for query `q`, best first: the Start Menu shortcuts in `found` (they are taken out of it) together with the
/// apps in `apps` that match by name, initials included ("vsc", "vs code"), which the file name search misses. An app
/// whose row or name a shortcut in `found` already has is left out, and so is a second shortcut of the same name (the
/// all-users and the user's Start Menu can both have one). Shortcuts in other accounts' Start Menus stay in `found` as
/// plain files. Order: match quality, then shorter names.
pub fn app_rows(found: &mut Vec<String>, apps: &[App], q: &str) -> Vec<String> {
    app_rows_in(found, apps, q, &own_start_menus(), |_| 0)
}

/// [`app_rows`] with the apps launched more often first among equally good matches ([`rank_level`]), as Start orders
/// them: `uses` gives the launches of an app by its lower-case name (`usage::count`). A weaker match still comes after:
/// an app found only by its initials or by letters inside a word stays below any whose word starts with the query.
pub fn app_rows_by(found: &mut Vec<String>, apps: &[App], q: &str, uses: impl Fn(&str) -> u32) -> Vec<String> {
    app_rows_in(found, apps, q, &own_start_menus(), uses)
}

pub(super) fn app_rows_in(found: &mut Vec<String>, apps: &[App], q: &str, menus: &[String], uses: impl Fn(&str) -> u32) -> Vec<String> {
    use std::cmp::Reverse;
    let lower_q = q.to_lowercase();
    let query = Query::new(&lower_q);
    if query.terms.is_empty() {
        return vec![];
    }
    let mut rows: Vec<(u8, Reverse<u32>, u8, usize, String, String)> = vec![]; // (level, launches, score, name length, lower name, row)
    let mut i = 0;
    while i < found.len() {
        if !is_own_start_menu_app(&found[i], menus) {
            i += 1;
            continue;
        }
        let p = found.remove(i);
        let file = p.rsplit('\\').next().unwrap_or(&p);
        let stem = file.get(..file.len().saturating_sub(4)).unwrap_or(file).to_lowercase();
        // the service matched it: at least "inside", and a name one typo away keeps that rather than ranking below a
        // shortcut whose name does not match at all (the catalog rows below get the plain FUZZY score)
        let s = App::shortcut(p.clone()).score(&query).filter(|&s| s < FUZZY).unwrap_or(3);
        rows.push((rank_level(s), Reverse(uses(&stem)), s, stem.chars().count(), canonical_key(&stem), p));
    }
    let mut extra: Vec<(u8, Reverse<u32>, u8, usize, String, String)> = apps
        .iter()
        .filter(|a| !rows.iter().any(|r| r.4 == canonical_key(&a.name) || r.5.eq_ignore_ascii_case(&a.row)))
        .filter_map(|a| {
            let s = a.score(&query)?;
            Some((rank_level(s), Reverse(uses(&a.lower)), s, a.lower.chars().count(), canonical_key(&a.name), a.row.clone()))
        })
        .collect();
    extra.sort();
    let mut seen = std::collections::HashSet::new();
    extra.retain(|r| seen.insert(r.4.clone())); // one row per app: the Apps folder can list it twice, in two languages
    extra.truncate(MAX_APP_ROWS);
    rows.extend(extra);
    rows.sort();
    let mut seen = std::collections::HashSet::new();
    rows.retain(|r| seen.insert(r.4.clone()));
    rows.into_iter().map(|r| r.5).collect()
}

/// The name a launch of search row `row` is counted under (lower case), as Start counts it: a shortcut's file name, an
/// Apps folder entry's display name (`name` looks it up). None for a row that is no app.
pub fn usage_name(row: &str, name: impl FnOnce(&str) -> Option<String>) -> Option<String> {
    if id_of(row).is_some() {
        return name(row).map(|n| n.to_lowercase());
    }
    is_start_menu_app(row).then(|| {
        let file = row.rsplit('\\').next().unwrap_or(row);
        file.get(..file.len().saturating_sub(4)).unwrap_or(file).to_lowercase()
    })
}

