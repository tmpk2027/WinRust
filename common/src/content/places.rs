//! Where a hit sits in the original text: line / column / paragraph of every place a query term
//! occurs, with the surrounding lines in their original case (AnyTXT-style preview), plus the
//! one-line snippet for the result row. Only files that already matched pay for this.
use super::Query;

/// One place a query term occurs in a file. `line`, `col` and `para` are 1-based; `offset` is the
/// number of chars before the hit; `term` is the query term that hit (lowercase); `context` is the
/// hit line and up to two lines either side as (line number, original line), long lines cut to
/// about 160 chars around the hit with `…` where cut.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub line: usize,
    pub col: usize,
    pub para: usize,
    pub offset: usize,
    pub term: String,
    pub context: Vec<(usize, String)>,
}

/// Places kept per file; `total` still counts the rest.
const KEEP: usize = 20;
/// Counting stops here: a file with more hits reports this, so a huge log cannot slow the search.
/// The scan itself also stops once this many places are counted (the first `KEEP` are long known).
const COUNT_CAP: usize = 999;

struct Line<'a> {
    char_start: usize,
    byte_start: usize,
    para: usize,
    text: &'a str,
}

/// The lines of `original` (no line terminators, a trailing `\r` dropped) with the paragraph each
/// belongs to: paragraphs are blocks of non-blank lines, numbered from 1.
fn lines(original: &str) -> Vec<Line<'_>> {
    let (mut out, mut chars, mut bytes, mut paras, mut in_para) = (Vec::new(), 0, 0, 0, false);
    for chunk in original.split_inclusive('\n') {
        let text = chunk.strip_suffix('\n').unwrap_or(chunk);
        let text = text.strip_suffix('\r').unwrap_or(text);
        if text.trim().is_empty() {
            in_para = false;
        } else if !in_para {
            paras += 1;
            in_para = true;
        }
        out.push(Line { char_start: chars, byte_start: bytes, para: paras.max(1), text });
        chars += chunk.chars().count();
        bytes += chunk.len();
    }
    out
}

/// Whether the chars starting here fold (lowercase, char by char) to `term`. Folding the original
/// char by char, never slicing it by offsets into a lowercased copy: lowercasing can change byte
/// lengths (`İ` folds to two chars), so a lower offset is not an original offset. A hit that only
/// exists inside such an expansion, or through whole-text folding (Greek final sigma), is not
/// located here; the caller then reports an empty list with a total of at least 1.
fn term_at(mut chars: impl Iterator<Item = char>, term: &[char]) -> bool {
    let mut at = 0;
    while at < term.len() {
        let Some(c) = chars.next() else { return false };
        if c.is_ascii() {
            if c.to_ascii_lowercase() != term[at] {
                return false;
            }
            at += 1;
        } else {
            for folded in c.to_lowercase() {
                if at >= term.len() {
                    return true; // the term ended inside this char's folding
                }
                if folded != term[at] {
                    return false;
                }
                at += 1;
            }
        }
    }
    true
}

/// A context line: whole when short; a long hit line is cut to about 160 chars around the hit
/// (more when the term itself is longer), a long neighbour to its first 160 chars.
fn context_line(text: &str, hit_byte: Option<usize>, term_chars: usize) -> String {
    if text.char_indices().nth(160).is_none() {
        return text.to_string();
    }
    let Some(hit) = hit_byte else {
        let end = text.char_indices().nth(160).map_or(text.len(), |(i, _)| i);
        return format!("{}\u{2026}", &text[..end]);
    };
    let (start, left) = match text[..hit].char_indices().rev().nth(79) {
        Some((i, _)) => (i, 80),
        None => (0, text[..hit].chars().count()), // fewer than 80 chars before the hit
    };
    let right = (160 - left).max(term_chars.min(160) + 20);
    let end = text[hit..].char_indices().nth(right).map_or(text.len(), |(i, _)| hit + i);
    let mut out = String::new();
    if start > 0 {
        out.push('\u{2026}');
    }
    out.push_str(&text[start..end]);
    if end < text.len() {
        out.push('\u{2026}');
    }
    out
}

/// Every place any AND/OR term of `q` occurs in `original`, in file order, one per position (the
/// longest term wins a shared position): the first `KEEP` places and the total count, capped at
/// `COUNT_CAP`. `lower` is only the caller's proof the file matched; locating folds the original.
pub(crate) fn locate(original: &str, q: &Query) -> (Vec<Place>, usize) {
    let mut terms: Vec<Vec<char>> = Vec::new();
    for term in q.groups.iter().flatten() {
        let chars: Vec<char> = term.chars().collect();
        if !chars.is_empty() && !terms.contains(&chars) {
            terms.push(chars);
        }
    }
    // (char offset, byte offset, term index) of the places kept, and the running total
    let (mut kept, mut total) = (Vec::new(), 0usize);
    for (char_at, (byte_at, c)) in original.char_indices().enumerate() {
        if total >= COUNT_CAP {
            break;
        }
        let first = if c.is_ascii() { c.to_ascii_lowercase() } else { c.to_lowercase().next().unwrap_or(c) };
        let mut best: Option<usize> = None;
        for (i, term) in terms.iter().enumerate() {
            if term[0] == first && term_at(original[byte_at..].chars(), term) && best.is_none_or(|b| term.len() > terms[b].len()) {
                best = Some(i);
            }
        }
        if let Some(term) = best {
            total += 1;
            if kept.len() < KEEP {
                kept.push((char_at, byte_at, term));
            }
        }
    }
    if total == 0 {
        return (Vec::new(), 1); // matched in the lowercased copy, unlocatable folding: see term_at
    }
    let lines = lines(original);
    let places = kept
        .into_iter()
        .map(|(char_at, byte_at, term)| {
            let at = lines.partition_point(|l| l.char_start <= char_at).saturating_sub(1);
            let line = &lines[at];
            let hit_byte = byte_at - line.byte_start;
            let context = (at.saturating_sub(2)..=(at + 2).min(lines.len() - 1))
                .map(|i| (i + 1, context_line(lines[i].text, (i == at).then_some(hit_byte), terms[term].len())))
                .collect();
            Place {
                line: at + 1,
                col: char_at - line.char_start + 1,
                para: line.para,
                offset: char_at,
                term: terms[term].iter().collect(),
                context,
            }
        })
        .collect();
    (places, total)
}

/// The text around the first hit, one line, for the result row's preview. Char-boundary safe on any script.
pub fn snippet(text: &str, q: &Query) -> String {
    let at = q.groups.iter().flatten().filter_map(|a| text.find(a.as_str()).map(|i| (i, a.len()))).min();
    let Some((i, len)) = at else { return String::new() };
    let start = text[..i].char_indices().rev().nth(39).map_or(0, |(j, _)| j);
    let end = text[i + len..].char_indices().nth(60).map_or(text.len(), |(j, _)| i + len + j);
    let mut out: String = text[start..end].split_whitespace().collect::<Vec<_>>().join(" ");
    if start > 0 {
        out.insert(0, '\u{2026}');
    }
    if end < text.len() {
        out.push('\u{2026}');
    }
    out
}
