//! Search inside files (AnyTXT-style, own code): `text:<words> [*.ext|ext:a,b] [path:C:\folder|C:\folder]`, words are ANDed,
//! `"a phrase"` is exact, `a|b` is OR, `!word`/`-word` excludes. The rust-search service names the
//! candidate files from its MFT index; this process reads them itself, with the user's own rights (the service runs as
//! SYSTEM and must never read a file on a user's behalf).
mod cache;
mod places;
mod stamp;

pub use places::{Place, snippet};

use crate::{extract, search::{self, Exclude, parse_excludes}};
use cache::{Cache, bloom};
use stamp::Stamp;
use std::sync::{LazyLock, Mutex, atomic::{AtomicUsize, Ordering::Relaxed}};

pub const PREFIX: &str = "text:";
/// First byte of a "list the files" request to the service, and of its reply's first line.
pub const LIST: char = '\u{2}';
const LIMIT: usize = 100;
// shortcut: bigger files are skipped (logs, dumps); stream them if that ever matters.
const MAX_SIZE: u64 = 16 << 20;
// OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS: reading a cloud placeholder would download it
const IN_CLOUD: u32 = 0x1000 | 0x40000 | 0x400000;
const EXTS: &str = "txt,text,md,rst,org,adoc,wiki,log,csv,tsv,json,jsonc,xml,yaml,yml,toml,ini,cfg,conf,env,html,htm,mht,eml,rtf,css,scss,less,js,mjs,cjs,ts,jsx,tsx,vue,svelte,rs,c,h,cpp,hpp,cc,cs,csproj,sln,java,kt,kts,py,go,rb,php,swift,lua,sql,sh,bash,zsh,ps1,psm1,bat,cmd,reg,rhai,tex,srt,ass,vtt,gradle,properties,diff,patch,ipynb,r,jl,dart,ex,exs,erl,hs,clj,scala,groovy,pl,pm,lock,pdf,doc,docx,xls,xlsx,ppt,pptx";

#[derive(Debug, PartialEq)]
pub struct Query {
    pub phrase: String, // lowercase, as typed (for display / the snippet anchor)
    pub groups: Vec<Vec<String>>, // each group: one alternative must be in the text (AND of ORs)
    pub nots: Vec<String>,        // none of these may be in the text
    pub exts: String,             // lowercase, comma separated
    pub folder: Option<String>,
}

/// One content hit: the file, the text around the first match (AnyTXT-style preview line), the
/// first places a term occurs (at most 20, original case) and how many places there are in all.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub path: String,
    pub snippet: String,
    pub places: Vec<Place>,
    pub total: usize,
}

/// Prefixes that mean "search inside files": the original `text:` plus the names people type from
/// AnyTXT / Everything habits. `all:`/`both:` are the launcher's unified mode, parsed there.
pub fn strip_prefix(q: &str) -> Option<&str> {
    let t = q.trim_start();
    // a Chinese IME's full-width colon counts the same: text：words
    ["text:", "text\u{ff1a}", "content:", "content\u{ff1a}", "full:", "full\u{ff1a}", "\u{5168}\u{6587}:", "\u{5168}\u{6587}\u{ff1a}", "anytxt:", "anytxt\u{ff1a}"]
        .iter().find_map(|p| t.get(..p.len()).filter(|h| h.eq_ignore_ascii_case(p)).map(|_| &t[p.len()..]))
}

pub fn is_content_query(q: &str) -> bool { strip_prefix(q).is_some() }

/// None: not a content search, or no words yet. A folder (`C:\...`) takes the rest of the line, so it may hold spaces.
pub fn parse(q: &str) -> Option<Query> { parse_body(strip_prefix(q)?) }

/// The same grammar without a prefix: the unified (filename + content) mode hands its words here.
pub fn parse_plain(q: &str) -> Option<Query> { parse_body(q) }

fn parse_body(body: &str) -> Option<Query> {
    // ext:/path:/site: first, so a path:'s `:\` is never taken for the trailing folder below
    let body = &body.replace("\u{ff1a}\\", ":\\"); // C：\Docs from a Chinese IME is C:\Docs
    let (mut rest, mut exts, explicit) = strip_tokens(body);
    let mut folder = None;
    if let Some(i) = rest.match_indices(":\\").map(|(i, _)| i).find_map(|i| {
        let start = i.checked_sub(1)?;
        (rest.as_bytes()[start].is_ascii_alphabetic() && (start == 0 || rest.as_bytes()[start - 1] == b' ')).then_some(start)
    }) {
        folder = Some(rest[i..].trim().trim_end_matches('\\').to_string());
        rest.truncate(i);
    }
    let mut rest = rest.trim();
    while let Some(e) = rest.rsplit(' ').next().and_then(|w| w.strip_prefix("*.")) {
        push_ext(&mut exts, e);
        rest = rest[..rest.len() - e.len() - 2].trim_end();
    }
    let (groups, nots) = terms(rest);
    (!groups.is_empty()).then(|| Query {
        phrase: rest.to_lowercase(),
        groups,
        nots,
        exts: if exts.is_empty() { EXTS.into() } else { exts.join(",") },
        folder: explicit.or(folder), // an explicit path:/site: wins over a trailing folder
    })
}

fn push_ext(exts: &mut Vec<String>, ext: &str) {
    let ext = ext.trim().trim_matches('"').trim_start_matches(['*', '.']).to_lowercase();
    if !ext.is_empty() && !exts.contains(&ext) { exts.push(ext); }
}

/// Lifts `ext:pdf,docx` (repeatable) and `path:`/`site:` folder tokens out of the query, wherever they
/// stand (`path:C:\Docs`, quoted `path:"C:\My Docs"` when it holds spaces); a token inside a quoted
/// phrase stays a phrase. Returns the remaining text, the extensions named and the folder named.
fn strip_tokens(body: &str) -> (String, Vec<String>, Option<String>) {
    let (mut rest, mut exts, mut folder, mut quoted, mut i) = (String::new(), Vec::new(), None, false, 0);
    while i < body.len() {
        let c = body[i..].chars().next().unwrap();
        let boundary = i == 0 || body[..i].ends_with(char::is_whitespace);
        let token = (!quoted && boundary).then(|| [("ext:", false), ("ext\u{ff1a}", false), ("path:", true), ("path\u{ff1a}", true), ("site:", true), ("site\u{ff1a}", true)].into_iter()
            .find(|(p, _)| body[i..].get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)))).flatten();
        let Some((prefix, is_path)) = token else {
            quoted ^= c == '"';
            rest.push(c);
            i += c.len_utf8();
            continue;
        };
        let value_at = i + prefix.len();
        let (value, end) = if is_path && body[value_at..].starts_with('"') {
            match body[value_at + 1..].find('"') {
                Some(j) => (&body[value_at + 1..value_at + 1 + j], value_at + j + 2),
                None => (&body[value_at + 1..], body.len()),
            }
        } else {
            let end = body[value_at..].find(char::is_whitespace).map_or(body.len(), |j| value_at + j);
            (&body[value_at..end], end)
        };
        if is_path {
            let named = value.trim().trim_end_matches('\\');
            if !named.is_empty() { folder = Some(if named.ends_with(':') { format!("{named}\\") } else { named.into() }); }
        } else {
            value.split(',').for_each(|e| push_ext(&mut exts, e));
        }
        rest.push(' ');
        i = end;
    }
    (rest, exts, folder)
}

/// Words of a content query: whitespace ANDs, `a|b` ORs, `!x`/`-x` excludes, `"two words"` is one exact phrase.
/// An unterminated quote takes the rest of the line as the phrase instead of failing the whole search.
fn terms(rest: &str) -> (Vec<Vec<String>>, Vec<String>) {
    let (mut groups, mut nots) = (Vec::new(), Vec::new());
    let mut chars = rest.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let neg = matches!(c, '!' | '-') && chars.clone().nth(1).is_some_and(|n| !n.is_whitespace());
        if neg { chars.next(); }
        let word: String = if chars.peek() == Some(&'"') {
            chars.next();
            chars.by_ref().take_while(|&c| c != '"').collect()
        } else {
            chars.by_ref().take_while(|c| !c.is_whitespace()).collect()
        };
        let word = word.trim().to_lowercase();
        if word.is_empty() { continue; }
        if neg {
            nots.extend(word.split('|').filter(|a| !a.is_empty()).map(str::to_string));
        } else {
            let alts: Vec<String> = word.split('|').filter(|a| !a.is_empty()).map(str::to_string).collect();
            if !alts.is_empty() { groups.push(alts); }
        }
    }
    (groups, nots)
}

/// Whether lowercased `text` satisfies every group and no exclusion.
pub fn matches(text: &str, q: &Query) -> bool {
    q.groups.iter().all(|g| g.iter().any(|a| text.contains(a.as_str()))) && q.nots.iter().all(|n| !text.contains(n.as_str()))
}

/// One copy for the process: loaded by the first search, written by one thread at a time, dropped by `release`.
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);

/// Saves what was learned and frees the memory (the search card closed). In a thread: the file is large.
pub fn release() {
    std::thread::spawn(|| {
        let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        c.save();
        *c = Cache::default();
    });
}

/// Up to 100 files holding the phrase, recently changed files first (the list only grows while it runs). None: there is no service to list files (or it is too old).
/// `alive` turning false (the user typed on) stops the reading; `found` gets the hits so far after each new one.
pub fn search(query: &Query, alive: impl Fn() -> bool + Sync, found: impl Fn(&[String]) + Sync) -> Option<Vec<String>> {
    search_hits(query, alive, |hits| found(&hits.iter().map(|h| h.path.clone()).collect::<Vec<_>>())).map(|hits| hits.into_iter().map(|h| h.path).collect())
}

/// `search` with a preview snippet per hit; `found` receives the hits so far after each new one.
pub fn search_hits(query: &Query, alive: impl Fn() -> bool + Sync, found: impl Fn(&[Hit]) + Sync) -> Option<Vec<Hit>> {
    let folder = query.folder.clone().or_else(|| std::env::var("USERPROFILE").ok())?;
    let drive = folder.chars().next()?.to_ascii_uppercase();
    let mut rules = search::excludes();
    // the profile's AppData is caches; a folder the user names is searched as asked
    rules.extend(parse_excludes(if query.folder.is_some() { ".git\nnode_modules" } else { ".git\nnode_modules\nAppData" }));
    let mine: Vec<&Exclude> = rules.iter().filter(|r| r.drive.is_none_or(|d| d == drive)).collect();
    if mine.iter().any(|r| r.hides_drive(drive)) { return Some(vec![]); }
    let head = format!("{LIST}{folder}{LIST}{}", query.exts);
    let reply = search::ask(drive, &search::request(&head, &mine))?.ok()?;
    let mut lines = reply.lines();
    if lines.next() != Some("\u{2}ok") { return None; }
    let files: Vec<&str> = lines.filter(|p| !search::hidden(&rules, p)).collect();
    let files = newest_first(&files, &alive);
    if !alive() { return Some(vec![]); } // typed past: do not load the cache for nothing
    {
        let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if !c.loaded { *c = Cache::load(); }
    }
    let hits = grep(&files, query, &CACHE, &alive, found);
    if alive() {
        CACHE.lock().unwrap_or_else(|e| e.into_inner()).save(); // a search that was typed past leaves it to the next one, or to `release`
    }
    Some(hits)
}

struct File<'a> {
    path: &'a str,
    last_write: u64,
    stamp: Option<Stamp>,
}

/// The files worth reading (there, not huge, not only in the cloud), most recently changed first.
fn newest_first<'a>(paths: &[&'a str], alive: &(impl Fn() -> bool + Sync)) -> Vec<File<'a>> {
    let (next, out) = (AtomicUsize::new(0), Mutex::new(Vec::with_capacity(paths.len())));
    each_thread(|| {
        let mut local = Vec::new();
        while alive() {
            let Some(&path) = paths.get(next.fetch_add(1, Relaxed)) else { break };
            let office = [".pdf", ".docx", ".xlsx", ".pptx"].iter().any(|e| path.len() > e.len() && path.as_bytes()[path.len() - e.len()..].eq_ignore_ascii_case(e.as_bytes()));
            let max_size = MAX_SIZE * if office { 4 } else { 1 };
            let Some(probed) = stamp::probe(path, max_size, IN_CLOUD) else { continue };
            local.push(File { path, last_write: probed.last_write, stamp: probed.stamp });
        }
        if !local.is_empty() { out.lock().unwrap_or_else(|e| e.into_inner()).extend(local); }
    });
    let mut out = out.into_inner().unwrap_or_else(|e| e.into_inner());
    out.sort_unstable_by(|a, b| b.last_write.cmp(&a.last_write).then(a.path.cmp(b.path)));
    out
}

fn each_thread(f: impl Fn() + Sync) {
    // more threads than cores: they mostly wait for the disk
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get() * 2).min(32);
    std::thread::scope(|s| for _ in 0..threads { s.spawn(&f); });
}

/// A file the cache rules out is not even opened.
fn grep(files: &[File], query: &Query, cache: &Mutex<Cache>, alive: impl Fn() -> bool + Sync, found: impl Fn(&[Hit]) + Sync) -> Vec<Hit> {
    let (next, hit_count) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let ordered = Mutex::new((0, vec![None; files.len()], Vec::new()));
    each_thread(|| {
        while alive() && hit_count.load(Relaxed) < LIMIT {
            let i = next.fetch_add(1, Relaxed);
            let Some(f) = files.get(i) else { break };
            let matched = file_hit(f, query, cache);
            // Indices are assigned in order. After LIMIT matches, no unassigned file
            // can rank ahead of all of them, but earlier reads must still finish.
            if matched.is_some() { hit_count.fetch_add(1, Relaxed); }
            let mut state = ordered.lock().unwrap_or_else(|e| e.into_inner());
            let (cursor, completed, hits) = &mut *state;
            completed[i] = Some(matched);
            // Publish only the contiguous completed prefix, regardless of read order.
            while hits.len() < LIMIT {
                let Some(slot @ Some(_)) = completed.get_mut(*cursor) else { break };
                if let Some((snippet, places, total)) = slot.take().unwrap() {
                    hits.push(Hit { path: files[*cursor].path.to_string(), snippet, places, total });
                    found(hits);
                }
                *cursor += 1;
            }
        }
    });
    ordered.into_inner().unwrap_or_else(|e| e.into_inner()).2
}

/// A matched file's snippet, places and total; places are located only for files that matched.
fn file_hit(f: &File, query: &Query, cache: &Mutex<Cache>) -> Option<(String, Vec<Place>, usize)> {
    // the bloom cache rules a file out only when some AND-group has no alternative it may hold
    let ruled_out = f.stamp.is_some_and(|s| {
        let c = cache.lock().unwrap_or_else(|e| e.into_inner());
        query.groups.iter().any(|g| g.iter().all(|a| c.may_hold(f.path, s, a) == Some(false)))
    });
    if ruled_out { return None; }
    let original = extract::text_original(f.path)?;
    let text = original.to_lowercase();
    if let Some(s) = f.stamp {
        let bloom = bloom(&text);
        cache.lock().unwrap_or_else(|e| e.into_inner()).put(f.path, s, bloom);
    }
    matches(&text, query).then(|| {
        let (places, total) = places::locate(&original, query);
        (snippet(&text, query), places, total)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::windows::fs::MetadataExt,
        path::{Path, PathBuf},
        time::{Duration, SystemTime, UNIX_EPOCH},
    };

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "winrust-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn set_mtime(path: &Path, secs: u64) {
        fs::File::options().write(true).open(path).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
    }

    /// Re-probes after the non-USN racy window when the volume has no active USN journal.
    fn probe_settled<'a>(paths: &[&'a str]) -> Vec<File<'a>> {
        let files = newest_first(paths, &|| true);
        if files.iter().all(|f| f.stamp.is_some()) {
            return files;
        }
        std::thread::sleep(Duration::from_millis(70));
        newest_first(paths, &|| true)
    }

    #[test]
    fn query_splits_phrase_extensions_and_folder() {
        let q = parse(r"text:Hello World *.RS *.md C:\My Projects\").unwrap();
        assert_eq!(q.phrase, "hello world");
        assert_eq!(q.groups, [["hello"], ["world"]]);
        assert_eq!(q.exts, "md,rs");
        assert_eq!(q.folder.as_deref(), Some(r"C:\My Projects"));
        assert_eq!(parse("text: todo").unwrap().exts, EXTS);
        assert_eq!(parse("text:"), None);
        assert_eq!(parse("text: *.rs"), None);
        assert_eq!(parse("notes"), None);
    }

    #[test]
    fn grep_reads_newest_first_and_the_cache_skips_the_rest() {
        let dir = temp_dir("grep");
        let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
        fs::write(&a, "NEEDLE").unwrap();
        fs::write(&b, "haystack").unwrap();
        let (a, b) = (a.to_str().unwrap(), b.to_str().unwrap());
        let files = probe_settled(&[b, a, "C:\\no such file"]);
        assert_eq!(files.len(), 2);
        let cache = Mutex::new(Cache::default());
        assert_eq!(grep(&files, &parse_plain("needle").unwrap(), &cache, || true, |_| ()).iter().map(|h| h.path.as_str()).collect::<Vec<_>>(), [a]);
        assert!(grep(&files, &parse_plain("needle").unwrap(), &cache, || false, |_| ()).is_empty());
        let c = cache.into_inner().unwrap();
        let stamp = |p: &str| files.iter().find(|f| f.path == p).unwrap().stamp.unwrap();
        let sa = stamp(a);
        let sb = stamp(b);
        assert_eq!(c.may_hold(a, sa, "needle"), Some(true));
        assert_eq!(c.may_hold(b, sb, "needle"), Some(false));
        let mut changed = sb;
        changed.last_write = 0;
        assert_eq!(c.may_hold(b, changed, "needle"), None, "a changed file is read again");
        let back = Cache::from_bytes(&c.to_bytes());
        assert_eq!(back.may_hold(b, sb, "hay"), Some(true));
        assert!(Cache::from_bytes(&c.to_bytes()[..20]).files.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn grep_publishes_ordered_prefixes_at_the_limit() {
        let dir = temp_dir("grep-limit");
        let now = SystemTime::now();
        let paths: Vec<_> = (0..=LIMIT).map(|i| {
            let path = dir.join(format!("{i:03}.txt"));
            let mut f = fs::File::create(&path).unwrap();
            use std::io::Write;
            f.write_all(b"needle").unwrap();
            if i == 0 {
                f.write_all(&vec![b'x'; 8 << 20]).unwrap();
            }
            drop(f);
            fs::File::options().write(true).open(&path).unwrap().set_modified(now - Duration::from_secs(i as u64 * 10)).unwrap();
            path.to_str().unwrap().to_owned()
        }).collect();
        let reversed: Vec<_> = paths.iter().rev().map(String::as_str).collect();
        let files = newest_first(&reversed, &|| true);
        let sorted: Vec<_> = files.iter().map(|f| f.path).collect();
        let cache = Mutex::new(Cache::default());
        let mut runs = Vec::new();
        for count in [LIMIT + 1, LIMIT, 1] {
            for _ in 0..2 {
                let callbacks = Mutex::new(Vec::<Vec<String>>::new());
                let hits: Vec<String> = grep(&files[..count], &parse_plain("needle").unwrap(), &cache, || true, |h| callbacks.lock().unwrap().push(h.iter().map(|x| x.path.clone()).collect())).into_iter().map(|h| h.path).collect();
                runs.push((count, hits, callbacks.into_inner().unwrap()));
            }
        }
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(sorted, paths.iter().map(String::as_str).collect::<Vec<_>>());
        for (count, hits, callbacks) in runs {
            assert_eq!(hits, paths[..count.min(LIMIT)]);
            assert_eq!(callbacks.len(), hits.len());
            for (i, prefix) in callbacks.iter().enumerate() {
                assert_eq!(prefix, &hits[..=i]);
            }
        }
    }

    #[test]
    fn grep_advances_past_cached_misses_and_files_that_disappear() {
        let dir = temp_dir("grep-misses");
        let paths: Vec<_> = ["cached.txt", "missing.txt", "match.txt"].iter().map(|name| dir.join(name)).collect();
        fs::write(&paths[0], "haystack").unwrap();
        fs::write(&paths[1], "needle").unwrap();
        fs::write(&paths[2], "needle").unwrap();
        let names: Vec<_> = paths.iter().map(|p| p.to_str().unwrap()).collect();
        let mut files = probe_settled(&names);
        files.sort_by_key(|f| names.iter().position(|p| *p == f.path).unwrap());
        let cache = Mutex::new(Cache::default());
        assert_eq!(grep(&files, &parse_plain("needle").unwrap(), &cache, || true, |_| ()).iter().map(|h| h.path.as_str()).collect::<Vec<_>>(), [names[1], names[2]]);
        fs::remove_file(&paths[1]).unwrap();
        let callbacks = Mutex::new(Vec::<Vec<String>>::new());
        let hits: Vec<String> = grep(&files, &parse_plain("needle").unwrap(), &cache, || true, |h| callbacks.lock().unwrap().push(h.iter().map(|x| x.path.clone()).collect())).into_iter().map(|h| h.path).collect();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(hits, [names[2]]);
        assert_eq!(callbacks.into_inner().unwrap(), vec![hits]);
    }

    #[test]
    fn inline_xlsx_cells_are_searchable_without_indexing_formulas() {
        use std::io::{Cursor, Write};
        use zip::{ZipWriter, write::SimpleFileOptions};
        let mut book = ZipWriter::new(Cursor::new(Vec::new()));
        let shared = r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><si><t>SharedValue</t></si></sst>"#;
        let sheet = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row>
          <c r="A1" t="inlineStr"><is><t>WinRustQ729</t></is></c>
          <c r="B1" t="inlineStr"><is><r><t>Rich</t></r><r><t>&#x4E2D;&#x6587;&amp;Text</t></r><rPh sb="0" eb="1"><t>phonetic</t></rPh></is></c>
          <c r="C1" t="s"><v>12345</v></c><c r="D1"><f>FORMULAONLY()</f><v>987654</v></c>
          <c r="E1" t="inlineStr"><is><t xml:space="preserve">end </t></is></c>
        </row></sheetData></worksheet>"#;
        let prefixed = r#"<x:worksheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><x:sheetData><x:row><x:c r="A1" t="inlineStr"><x:is><x:t>OtherSheet</x:t></x:is></x:c></x:row></x:sheetData></x:worksheet>"#;
        for (name, part) in [("xl/sharedStrings.xml", shared), ("xl/worksheets/sheet1.xml", sheet), ("xl/worksheets/sheet2.xml", prefixed)] {
            book.start_file(name, SimpleFileOptions::default()).unwrap();
            book.write_all(part.as_bytes()).unwrap();
        }
        let dir = std::env::temp_dir().join(format!("winrust-inline-xlsx-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("inline.xlsx");
        fs::write(&path, book.finish().unwrap().into_inner()).unwrap();
        let name = path.to_str().unwrap();
        let files = newest_first(&[name], &|| true);
        let cache = Mutex::new(Cache::default());
        let mut results = Vec::new();
        for _ in 0..2 {
            for (phrase, expected) in [("winrustq729", true), ("rich\u{4e2d}\u{6587}&text", true), ("sharedvalue", true), ("othersheet", true), ("end ", true), ("winrustq729rich", false), ("12345", false), ("formulaonly", false), ("987654", false), ("phonetic", false)] {
                results.push((phrase, expected, !grep(&files, &parse_plain(phrase).unwrap(), &cache, || true, |_| ()).is_empty()));
            }
        }
        fs::remove_dir_all(&dir).unwrap();
        for (phrase, expected, got) in results {
            assert_eq!(got, expected, "{phrase}");
        }
    }

    #[test]
    fn caches_from_before_new_text_extraction_start_over() {
        let mut c = Cache::default();
        let s = Stamp { last_write: 1, size: 2, change_time: 3, volume_serial: 4, file_id: [5; 16], usn: 6 };
        c.put(r"C:\be.txt", s, vec![]);
        let mut saved = c.to_bytes();
        assert_eq!(Cache::from_bytes(&saved).files.len(), 1);
        for old in [b"RSTXT001", b"RSTXT002", b"RSTXT003"] {
            saved[..8].copy_from_slice(old);
            assert!(Cache::from_bytes(&saved).files.is_empty());
        }
    }

    #[test]
    fn the_cache_does_not_hide_a_short_file_with_a_short_phrase() {
        let dir = temp_dir("short");
        let s = dir.join("s.txt");
        fs::write(&s, "ab").unwrap();
        let s = s.to_str().unwrap();
        let files = probe_settled(&[s]);
        let cache = Mutex::new(Cache::default());
        assert_eq!(grep(&files, &parse_plain("ab").unwrap(), &cache, || true, |_| ()).iter().map(|h| h.path.as_str()).collect::<Vec<_>>(), [s]);
        // the cache knows the file now: it must still be read for a phrase it can hold
        assert_eq!(grep(&files, &parse_plain("ab").unwrap(), &cache, || true, |_| ()).iter().map(|h| h.path.as_str()).collect::<Vec<_>>(), [s], "a two-byte file is not ruled out by its cached bloom");
        assert!(grep(&files, &parse_plain("abc").unwrap(), &cache, || true, |_| ()).is_empty(), "it cannot hold a three-byte phrase");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn grep_finds_replaced_file_with_same_size_and_mtime() {
        let dir = temp_dir("replace-same-stamp");
        let (report, old, next) = (dir.join("report.txt"), dir.join("old.txt"), dir.join("next.txt"));
        fs::write(&report, "orange").unwrap();
        set_mtime(&report, 1_700_000_000);
        let orig_meta = fs::metadata(&report).unwrap();
        let report_str = report.to_str().unwrap();

        let before = probe_settled(&[report_str]);
        assert_eq!(before.len(), 1);
        let before_stamp = before[0].stamp.unwrap();
        let cache = Mutex::new(Cache::default());
        assert!(grep(&before, &parse_plain("needle").unwrap(), &cache, || true, |_| ()).is_empty());
        assert_eq!(cache.lock().unwrap().may_hold(report_str, before_stamp, "needle"), Some(false));
        let saved = cache.lock().unwrap().to_bytes();

        fs::write(&next, "needle").unwrap();
        set_mtime(&next, 1_700_000_000);
        fs::rename(&report, &old).unwrap();
        fs::rename(&next, &report).unwrap();
        let new_meta = fs::metadata(&report).unwrap();
        assert_eq!(new_meta.len(), orig_meta.len());
        assert_eq!(new_meta.last_write_time(), orig_meta.last_write_time());

        let after = probe_settled(&[report_str]);
        assert_eq!(after.len(), 1);
        let after_stamp = after[0].stamp.unwrap();
        assert_ne!(after_stamp, before_stamp);
        assert_eq!(grep(&after, &parse_plain("needle").unwrap(), &cache, || true, |_| ()).iter().map(|h| h.path.as_str()).collect::<Vec<_>>(), [report_str]);
        assert_eq!(cache.lock().unwrap().may_hold(report_str, after_stamp, "orange"), Some(false));

        let reloaded = Mutex::new(Cache::from_bytes(&saved));
        assert_eq!(grep(&after, &parse_plain("needle").unwrap(), &reloaded, || true, |_| ()).iter().map(|h| h.path.as_str()).collect::<Vec<_>>(), [report_str]);

        let fresh = Mutex::new(Cache::default());
        assert_eq!(grep(&after, &parse_plain("needle").unwrap(), &fresh, || true, |_| ()).iter().map(|h| h.path.as_str()).collect::<Vec<_>>(), [report_str]);

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn grep_finds_inplace_edit_with_preserved_mtime_and_size() {
        let dir = temp_dir("inplace-same-stamp");
        let report = dir.join("report.txt");
        fs::write(&report, "orange").unwrap();
        set_mtime(&report, 1_700_000_000);
        let orig_meta = fs::metadata(&report).unwrap();
        let report_str = report.to_str().unwrap();

        let before = probe_settled(&[report_str]);
        assert_eq!(before.len(), 1);
        let before_stamp = before[0].stamp.unwrap();
        let cache = Mutex::new(Cache::default());
        assert!(grep(&before, &parse_plain("needle").unwrap(), &cache, || true, |_| ()).is_empty());
        assert_eq!(cache.lock().unwrap().may_hold(report_str, before_stamp, "needle"), Some(false));
        let saved = cache.lock().unwrap().to_bytes();

        {
            use std::io::Write;
            let mut f = fs::File::options().write(true).open(&report).unwrap();
            f.write_all(b"needle").unwrap();
            f.set_modified(UNIX_EPOCH + Duration::from_secs(1_700_000_000)).unwrap();
        }
        let new_meta = fs::metadata(&report).unwrap();
        assert_eq!(new_meta.len(), orig_meta.len());
        assert_eq!(new_meta.last_write_time(), orig_meta.last_write_time());

        let after = newest_first(&[report_str], &|| true);
        assert_eq!(after.len(), 1);
        assert_eq!(grep(&after, &parse_plain("needle").unwrap(), &cache, || true, |_| ()).iter().map(|h| h.path.as_str()).collect::<Vec<_>>(), [report_str]);

        let reloaded = Mutex::new(Cache::from_bytes(&saved));
        assert_eq!(grep(&after, &parse_plain("needle").unwrap(), &reloaded, || true, |_| ()).iter().map(|h| h.path.as_str()).collect::<Vec<_>>(), [report_str]);

        let fresh = Mutex::new(Cache::default());
        assert_eq!(grep(&after, &parse_plain("needle").unwrap(), &fresh, || true, |_| ()).iter().map(|h| h.path.as_str()).collect::<Vec<_>>(), [report_str]);

        let settled = probe_settled(&[report_str]);
        let settled_stamp = settled[0].stamp.unwrap();
        assert_ne!(settled_stamp, before_stamp);
        assert_eq!(grep(&settled, &parse_plain("needle").unwrap(), &cache, || true, |_| ()).iter().map(|h| h.path.as_str()).collect::<Vec<_>>(), [report_str]);
        assert_eq!(cache.lock().unwrap().may_hold(report_str, settled_stamp, "orange"), Some(false));

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn grep_rereads_when_stamp_cannot_be_established() {
        let dir = temp_dir("no-stamp");
        let report = dir.join("report.txt");
        fs::write(&report, "needle").unwrap();
        let report_str = report.to_str().unwrap();

        let cached_stamp = Stamp { last_write: 1, size: 6, change_time: 2, volume_serial: 3, file_id: [4; 16], usn: 5 };
        let mut c = Cache::default();
        c.put(report_str, cached_stamp, bloom("orange"));
        assert_eq!(c.may_hold(report_str, cached_stamp, "needle"), Some(false));
        let cache = Mutex::new(c);

        let files = [File { path: report_str, last_write: 1, stamp: None }];
        assert_eq!(grep(&files, &parse_plain("needle").unwrap(), &cache, || true, |_| ()).iter().map(|h| h.path.as_str()).collect::<Vec<_>>(), [report_str]);

        let empty = Mutex::new(Cache::default());
        assert_eq!(grep(&files, &parse_plain("needle").unwrap(), &empty, || true, |_| ()).iter().map(|h| h.path.as_str()).collect::<Vec<_>>(), [report_str]);
        assert!(empty.into_inner().unwrap().files.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn content_terms_and_or_not_and_quotes() {
        let q = parse("content:alpha beta|gamma !delta -epsilon \"two words\"").unwrap();
        assert_eq!(q.groups, vec![vec!["alpha"], vec!["beta", "gamma"], vec!["two words"]]);
        assert_eq!(q.nots, ["delta", "epsilon"]);
        assert!(matches("alpha gamma two words", &q));
        assert!(!matches("alpha two words", &q), "an OR group with no hit fails");
        assert!(!matches("alpha beta two words delta", &q), "an excluded word fails");
        assert!(parse("full:needle").is_some() && parse_plain("needle").is_some());
        // a Chinese IME's full-width colon, in the prefix, the tokens and the drive
        assert_eq!(parse("text\u{ff1a}needle").unwrap().groups, [["needle"]]);
        assert_eq!(parse("\u{5168}\u{6587}\u{ff1a}needle").unwrap().groups, [["needle"]]);
        let q = parse("text\u{ff1a}needle ext\u{ff1a}pdf C\u{ff1a}\\Docs").unwrap();
        assert_eq!((q.exts.as_str(), q.folder.as_deref()), ("pdf", Some(r"C:\Docs")));
        assert!(parse("text:!only-not").is_none(), "exclusions alone search nothing");
    }

    #[test]
    fn snippet_is_one_line_and_char_safe() {
        let q = parse_plain("needle").unwrap();
        let text = format!("{} needle\nnext {}", "\u{4e2d}".repeat(80), "x".repeat(120));
        let snip = snippet(&text, &q);
        assert!(snip.contains("needle next") && !snip.contains('\n'));
        assert!(snip.starts_with('\u{2026}') && snip.ends_with('\u{2026}'));
    }

    #[test]
    fn places_give_line_col_para_offset_and_original_case_context() {
        let q = parse_plain("alpha").unwrap();
        let text = "Alpha beta\nsecond ALPHA line\n\nNew para alpha end\nlast";
        let (places, total) = places::locate(text, &q);
        assert_eq!(total, 3);
        assert_eq!(places.len(), 3);
        assert_eq!((places[0].line, places[0].col, places[0].para, places[0].offset), (1, 1, 1, 0));
        assert_eq!((places[1].line, places[1].col, places[1].para, places[1].offset), (2, 8, 1, 18));
        assert_eq!((places[2].line, places[2].col, places[2].para, places[2].offset), (4, 10, 2, 39));
        assert!(places.iter().all(|p| p.term == "alpha"));
        assert_eq!(places[1].context, [(1, "Alpha beta".into()), (2, "second ALPHA line".into()), (3, "".into()), (4, "New para alpha end".into())]);
        assert_eq!(places[0].context.first().unwrap().0, 1, "no lines above the first");
        assert_eq!(places[2].context.last().unwrap(), &(5, "last".to_string()));
    }

    #[test]
    fn places_count_every_term_once_per_position_and_cap() {
        let (places, total) = places::locate("cat dog cat", &parse_plain("cat dog").unwrap());
        assert_eq!(total, 3);
        assert_eq!(places.iter().map(|p| p.term.as_str()).collect::<Vec<_>>(), ["cat", "dog", "cat"]);
        // OR alternatives hitting the same position are one place, the longest term named
        let (places, total) = places::locate("alpha alpha", &parse_plain("alp|alpha").unwrap());
        assert_eq!((places.len(), total), (2, 2));
        assert!(places.iter().all(|p| p.term == "alpha"));
        let (places, total) = places::locate(&"x ".repeat(30), &parse_plain("x").unwrap());
        assert_eq!((places.len(), total), (20, 30), "20 places kept, all counted");
        assert_eq!(places[19].offset, 38);
        let (places, total) = places::locate(&"x ".repeat(1500), &parse_plain("x").unwrap());
        assert_eq!((places.len(), total), (20, 999), "the count caps at 999");
    }

    #[test]
    fn places_locate_chinese_and_cut_long_lines_around_the_hit() {
        let (places, total) = places::locate("\u{4f60}\u{597d}\u{4e16}\u{754c}\n\u{7b2c}\u{4e8c}\u{884c}\u{4f60}\u{597d}", &parse_plain("\u{4f60}\u{597d}").unwrap());
        assert_eq!(total, 2);
        assert_eq!((places[0].line, places[0].col, places[0].offset), (1, 1, 0));
        assert_eq!((places[1].line, places[1].col, places[1].offset), (2, 4, 8));
        let long = format!("{} Needle {}", "a".repeat(200), "b".repeat(200));
        let (places, _) = places::locate(&long, &parse_plain("needle").unwrap());
        let line = &places[0].context[0].1;
        assert!(line.contains("Needle"), "original case kept: {line}");
        assert!(line.chars().count() <= 162 && line.starts_with('\u{2026}') && line.ends_with('\u{2026}'), "{line}");
    }

    #[test]
    fn ext_and_path_tokens_parse_beside_the_old_syntax() {
        let q = parse(r"text:needle ext:PDF,docx ext:.md path:C:\Docs").unwrap();
        assert_eq!(q.groups, [["needle"]]);
        assert_eq!(q.phrase, "needle");
        assert_eq!(q.exts, "pdf,docx,md");
        assert_eq!(q.folder.as_deref(), Some(r"C:\Docs"));
        let q = parse(r#"text:needle site:"C:\My Docs" *.rs"#).unwrap();
        assert_eq!(q.folder.as_deref(), Some(r"C:\My Docs"));
        assert_eq!(q.exts, "rs");
        assert_eq!(q.groups, [["needle"]]);
        // tokens anywhere, coexisting with a trailing folder and *.ext; the path:'s :\ is not the folder
        let q = parse(r"text:ext:pdf needle C:\Docs").unwrap();
        assert_eq!((q.exts.as_str(), q.folder.as_deref()), ("pdf", Some(r"C:\Docs")));
        let q = parse(r"text:needle path:C:\Docs *.pdf").unwrap();
        assert_eq!((q.exts.as_str(), q.folder.as_deref()), ("pdf", Some(r"C:\Docs")));
        let q = parse(r"text:needle C:\Docs ext:pdf").unwrap();
        assert_eq!((q.exts.as_str(), q.folder.as_deref()), ("pdf", Some(r"C:\Docs")));
        // a token inside a quoted phrase is a phrase, and ext: alone searches nothing
        assert_eq!(parse("text:\"ext:pdf\"").unwrap().groups, [["ext:pdf"]]);
        assert_eq!(parse("text:ext:pdf"), None);
        assert_eq!(parse(r"text:needle path:C:\").unwrap().folder.as_deref(), Some(r"C:\"));
    }

    #[test]
    fn grep_hits_carry_places_and_total() {
        let dir = temp_dir("grep-places");
        let a = dir.join("a.txt");
        fs::write(&a, "Hello Needle\nneedle again").unwrap();
        let a = a.to_str().unwrap();
        let files = probe_settled(&[a]);
        let cache = Mutex::new(Cache::default());
        let hits = grep(&files, &parse_plain("needle").unwrap(), &cache, || true, |_| ());
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].total, 2);
        assert_eq!(hits[0].places.len(), 2);
        assert_eq!((hits[0].places[0].line, hits[0].places[0].col), (1, 7));
        assert!(hits[0].places[0].context.iter().any(|(_, l)| l == "Hello Needle"), "context keeps the original case");
        assert!(hits[0].snippet.contains("needle"), "the snippet stays lowercased as before");
    }
}
