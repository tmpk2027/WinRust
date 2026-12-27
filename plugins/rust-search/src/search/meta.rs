//! The metadata half of a syntax query (`size:`/`dm:`/`file:`/`folder:`/`sort:`): stat, filter, order.
//! Runs after the index lock is dropped, so a broad query stalls neither other searches nor the journal.
use crate::query::{Query, Sort, days_from_civil};
use crate::search::{JUNK, SHOW};
use winrust_common::search::path_tier;

/// Local wall-clock now as naive Unix seconds (what `dm:` ranges are in), from the zone offset Windows reports.
pub(crate) fn now_local() -> i64 {
    use windows_sys::Win32::System::SystemInformation::{GetLocalTime, SYSTEMTIME};
    let mut t = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut t) };
    days_from_civil(t.wYear as i64, t.wMonth as u32, t.wDay as u32) * 86_400
        + t.wHour as i64 * 3600 + t.wMinute as i64 * 60 + t.wSecond as i64
}

pub(crate) struct Pending {
    q: Query,
    rows: Vec<(u8, String)>, // (rank, path)
    offset: usize,
}

impl Pending {
    pub(crate) fn new(q: Query, rows: Vec<(u8, String)>, offset: usize) -> Pending {
        Pending { q, rows, offset }
    }

    /// Stat, filter, order and cut the page. Runs with no index lock held (see `Work`).
    pub(crate) fn finish(self) -> (Vec<String>, usize) {
        let Pending { q, rows: candidates, offset } = self;
        let stat = q.needs_meta() || q.sort.is_some_and(Sort::needs_meta);
        let zone = now_local() - std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        // (rank, path, size, modified local seconds)
        let mut rows: Vec<(u8, String, u64, i64)> = Vec::with_capacity(candidates.len());
        for (rank, p) in candidates {
            let (mut size, mut mtime) = (0, 0);
            if stat {
                let Ok(m) = std::fs::metadata(&p) else {
                    if q.needs_meta() { continue; } // cannot verify the filter: not a hit
                    rows.push((rank, p, 0, 0));
                    continue;
                };
                size = m.len();
                mtime = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs() as i64) + zone;
                if !q.meta_ok(m.is_dir(), size, mtime) {
                    continue;
                }
            }
            rows.push((rank, p, size, mtime));
    }
    let total = rows.len();
    match q.sort {
        Some(Sort::SizeDesc) => rows.sort_unstable_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.cmp(&b.1))),
        Some(Sort::SizeAsc) => rows.sort_unstable_by(|a, b| a.2.cmp(&b.2).then_with(|| a.1.cmp(&b.1))),
        Some(Sort::DmDesc) => rows.sort_unstable_by(|a, b| b.3.cmp(&a.3).then_with(|| a.1.cmp(&b.1))),
        Some(Sort::DmAsc) => rows.sort_unstable_by(|a, b| a.3.cmp(&b.3).then_with(|| a.1.cmp(&b.1))),
        Some(Sort::NameAsc) => rows.sort_unstable_by_cached_key(|r| r.1.to_lowercase()),
        Some(Sort::NameDesc) => rows.sort_unstable_by_cached_key(|r| std::cmp::Reverse(r.1.to_lowercase())),
        None => rows.sort_unstable_by_cached_key(|(rank, p, _, _)| {
            let l = p.to_lowercase();
            (path_tier(&l), *rank, JUNK.iter().any(|j| l.contains(j)) as u8, p.len(), p.clone())
        }),
    }
    (rows.into_iter().skip(offset).take(SHOW).map(|r| r.1).collect(), total)
    }
}


/// A reply ready to send, or one whose metadata work still runs (after the index lock is dropped).
pub(crate) enum Reply {
    Done(String),
    Pending(Pending, usize),
}

impl Reply {
    pub(crate) fn finish(self) -> String {
            match self {
                Reply::Done(out) => out,
                Reply::Pending(pending, offset) => {
                    let (paths, total) = pending.finish();
                    format_page(&paths, total, offset)
                }
            }
    }
}

fn format_page(paths: &[String], total: usize, offset: usize) -> String {
    let mut out = paths.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    let remaining = total.saturating_sub(offset + paths.len());
    if remaining > 0 {
        out += &format!("... {remaining} more (page:{})\n", offset / SHOW + 2);
    }
    out
}

