//! Where the parts of the batch rename window are, and which lines of its preview are in view.
use crate::*;

/// The fields, in the order of the window: base name, find, replace with, prefix, suffix, extension,
/// numbering start, numbering digits.
pub(super) const FIELDS: usize = 8;
pub(super) const ROW: i32 = 20; // a line of the preview

pub(super) struct Lay {
    pub labels: [RECT; FIELDS], pub fields: [RECT; FIELDS], // a label and the pill of its edit box
    pub case: RECT, pub number: RECT, // the two chips: letter case, numbering on or off
    pub preview: RECT, pub problem: RECT, pub cancel: RECT, pub rename: RECT,
}

impl Lay {
    /// How many lines the preview has room for.
    pub fn lines(&self) -> usize { ((self.preview.bottom - self.preview.top) / ui::sc(ROW)) as usize }
}

/// The lines of the preview: the first one and their number. When not all `total` fit, the last line is for "and N more".
pub(super) fn in_view(total: usize, lines: usize, first: usize) -> (usize, usize) {
    if total <= lines { return (0, total); }
    let shown = lines.saturating_sub(1);
    (first.min(total - shown), shown)
}

pub(super) fn lay(w: i32, h: i32) -> Lay {
    let (pad, gap) = (ui::sc(24), ui::sc(8));
    let r = |left, top, right, bottom| RECT { left, top, right, bottom };
    let half = (w - 2 * pad - gap) / 2;
    let cell = |x: i32, row: i32, width: i32, label: i32| {
        let top = ui::sc(16 + row * 40);
        (r(x, top, x + label, top + ui::sc(32)), r(x + label, top, x + width, top + ui::sc(32)))
    };
    let right = pad + half + gap;
    let quarter = (half - gap) / 2;
    let cells = [
        cell(pad, 0, w - 2 * pad, ui::sc(96)),       // base name
        cell(pad, 1, half, ui::sc(84)),              // find
        cell(right, 1, half, ui::sc(84)),            // replace with
        cell(pad, 2, half, ui::sc(84)),              // prefix
        cell(right, 2, half, ui::sc(84)),            // suffix
        cell(pad, 3, half, ui::sc(84)),              // extension
        cell(right, 4, quarter, ui::sc(48)),         // numbering start
        cell(right + quarter + gap, 4, quarter, ui::sc(48)), // numbering digits
    ];
    let chip = |x: i32, row: i32| { let top = ui::sc(16 + row * 40); r(x, top, x + half, top + ui::sc(32)) };
    let (bw, bottom) = (ui::sc(120), h - ui::sc(20));
    let rename = r(w - pad - bw, bottom - ui::sc(32), w - pad, bottom);
    let cancel = r(rename.left - gap - bw, rename.top, rename.left - gap, bottom);
    let problem = r(pad, rename.top - ui::sc(30), w - pad, rename.top - ui::sc(8));
    let preview = r(pad, ui::sc(16 + 5 * 40), w - pad, problem.top - ui::sc(4));
    Lay { labels: cells.map(|c| c.0), fields: cells.map(|c| c.1), case: chip(right, 3), number: chip(pad, 4), preview, problem, cancel, rename }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_preview_reaches_every_name() {
        use super::in_view;
        assert_eq!(in_view(5, 9, 3), (0, 5)); // all of them fit
        assert_eq!(in_view(9, 9, 0), (0, 9));
        assert_eq!(in_view(10, 9, 0), (0, 8)); // "and 2 more"
        assert_eq!(in_view(10, 9, 1), (1, 8));
        assert_eq!(in_view(10, 9, 7), (2, 8)); // the last name, nothing below it
        assert_eq!(in_view(3, 0, 1), (1, 0)); // no room at all
    }
}
