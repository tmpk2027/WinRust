//! The table header as in Windows' Task Manager: right-click picks the columns, dragging a header moves its column.
//! Sorting follows TreeDataGrid: a click cycles one column (first direction, reversed, back to the page default),
//! Shift+click adds or cycles a secondary key, Ctrl+click clears to the page default.
use super::*;

/// A pressed column header: a click sorts, a drag moves the column.
#[derive(Clone, Copy)]
pub struct HeadDrag {
    page: Page,
    /// The number of the header among the shown ones.
    at: usize,
    x0: i32,
    moving: bool,
}

impl App {
    /// The page's columns in their order, the hidden ones too.
    fn col_order(&self, page: Page) -> order::Order {
        order::whole(self.data.borrow().cfg.cols.get(&(page as usize)), columns(page).len())
    }

    fn set_col_order(&self, page: Page, o: Option<order::Order>) {
        {
            let mut d = self.data.borrow_mut();
            match o {
                Some(o) => {
                    d.cfg.cols.insert(page as usize, o);
                }
                None => {
                    d.cfg.cols.remove(&(page as usize));
                    d.cfg.colw.remove(&(page as usize));
                }
            }
        }
        self.save_settings();
        self.invalidate();
    }

    /// The header's menu; the first column (the name) cannot be hidden, so it is not listed.
    pub(super) fn header_menu(&self) -> Vec<MI> {
        let page = self.ui.borrow().page;
        let shown = order::shown(&self.col_order(page));
        let mut v: Vec<MI> = columns(page).iter().enumerate().skip(1).map(|(i, c)| MI::Check(c.title, Act::ToggleCol(i), shown.contains(&i))).collect();
        v.push(MI::Sep);
        v.push(MI::Item(t!("Сбросить сортировку", "Clear sort", ja: "並べ替えを解除", pt: "Limpar ordenação", zh: "清除排序", es: "Borrar ordenación", de: "Sortierung löschen", fr: "Effacer le tri", tr: "Sıralamayı temizle", tw: "清除排序", cs: "Zrušit řazení", ko: "정렬 지우기", uk: "Скинути сортування"), Act::ClearSort));
        v.push(MI::Item(t!("Вернуть колонки по умолчанию", "Reset columns", ja: "列を既定に戻す", pt: "Restaurar colunas", zh: "恢复默认列", es: "Restablecer columnas", de: "Spalten zurücksetzen", fr: "Réinitialiser les colonnes", tr: "Sütunları sıfırla", tw: "重設欄位", cs: "Obnovit sloupce", ko: "열 초기화", uk: "Скинути стовпці"), Act::ResetCols));
        v
    }

    pub(super) fn toggle_col(&self, col: usize) {
        let page = self.ui.borrow().page;
        let mut o = self.col_order(page);
        order::toggle(&mut o, col);
        // a sort key on a column that is gone would look unsorted: drop those keys, keep the rest
        let shown = order::shown(&o);
        let cur = self.ui.borrow().sort_of(page);
        let kept: SortSpec = cur.iter().copied().filter(|k| shown.contains(&k.0)).collect();
        if kept.len() != cur.len() {
            self.sort_by(page, if kept.is_empty() { default_sorts(page) } else { kept });
        }
        self.set_col_order(page, Some(o));
    }

    pub(super) fn reset_cols(&self) {
        let page = self.ui.borrow().page;
        self.set_col_order(page, None);
    }

    pub(super) fn clear_sort(&self) {
        let page = self.ui.borrow().page;
        self.sort_by(page, default_sorts(page));
    }

    fn sort_by(&self, page: Page, by: SortSpec) {
        {
            let mut ui = self.ui.borrow_mut();
            ui.sorts.insert(page, by);
            // an explicit sort click must apply at once, even though the pointer is in the header
            ui.hold = None;
            ui.rows.clear();
        }
        self.rebuild();
        self.save_settings(); // the Processes sort (all keys) survives a restart
    }

    /// A click on the shown header number `at` (see `next_sorts` for the plain / Shift / Ctrl meanings).
    fn sort_click(&self, page: Page, at: usize) {
        let by = {
            let ui = self.ui.borrow();
            let Some(i) = ui.lay.as_ref().and_then(|l| l.cols.get(at).copied()) else { return };
            let Some(c) = columns(page).get(i).copied() else { return };
            let first_desc = c.align == Align::Right || c.metric.is_some();
            let (shift, ctrl) = unsafe { (GetKeyState(VK_SHIFT) < 0, GetKeyState(VK_CONTROL) < 0) };
            next_sorts(&ui.sort_of(page), i, first_desc, default_sort(page), shift, ctrl)
        };
        self.sort_by(page, by);
    }

    pub(super) fn head_down(&self, at: usize, x: i32) {
        let mut ui = self.ui.borrow_mut();
        ui.head_drag = Some(HeadDrag { page: ui.page, at, x0: x, moving: false });
    }

    /// True while a header is pressed: the pointer then does nothing else.
    pub(super) fn head_move(&self, ui: &mut Ui, x: i32) -> bool {
        let Some(h) = ui.head_drag.as_mut() else { return false };
        h.moving |= (x - h.x0).abs() > (6.0 * self.scale) as i32;
        ui.hit = Hit::Header(h.at);
        true
    }

    /// The button went up over the header drag `h`: a click sorts, a drag drops the column.
    pub(super) fn head_up(&self, h: HeadDrag) {
        let (page, gap) = {
            let ui = self.ui.borrow();
            (ui.page, ui.lay.as_ref().and_then(|l| order::drop_gap(&l.col_x, h.at, ui.mouse.0)))
        };
        if page != h.page {
            return; // the page changed under the pressed button
        }
        if !h.moving {
            self.sort_click(page, h.at);
        } else if let Some(gap) = gap {
            let mut o = self.col_order(page);
            order::move_to(&mut o, h.at, gap);
            self.set_col_order(page, Some(o));
        }
    }

    /// The mouse was taken away in the middle of a drag (Alt+Tab, a message box): a moved column stays where it was, a
    /// width or the scroll bar stays as it is now. The button goes up elsewhere, so nobody else ends the drag.
    pub fn on_capture_lost(&self) {
        let (any, resized) = {
            let Ok(mut ui) = self.ui.try_borrow_mut() else { return };
            let resized = ui.col_drag.take().is_some();
            (ui.head_drag.take().is_some() | ui.drag.take().is_some() | resized, resized)
        };
        if resized {
            self.save_settings();
        }
        if any {
            self.invalidate();
        }
    }

    /// The border where the dragged column would land; None while it would stay.
    pub fn drop_line(&self, ui: &Ui, lay: &Lay) -> Option<i32> {
        let h = ui.head_drag.filter(|h| h.moving && h.page == ui.page)?;
        lay.col_x.get(order::drop_gap(&lay.col_x, h.at, ui.mouse.0)?).copied()
    }
}

/// The sort after a header click, TreeDataGrid-style. Plain: one key, cycling first direction → reversed → the
/// page default (tri-state clear). Shift: the column joins as the next key, then cycles, then leaves; removing
/// the last key falls back to the page default, so the list is never silently unsorted. Ctrl: clear to default.
fn next_sorts(cur: &[(usize, bool)], col: usize, first_desc: bool, default: (usize, bool), shift: bool, ctrl: bool) -> SortSpec {
    if ctrl {
        return vec![default];
    }
    if shift {
        let mut out: SortSpec = cur.to_vec();
        match out.iter().position(|k| k.0 == col) {
            None => out.push((col, first_desc)),
            Some(at) if out[at].1 == first_desc => out[at].1 = !first_desc,
            Some(at) => {
                out.remove(at);
            }
        }
        return if out.is_empty() { vec![default] } else { out };
    }
    if cur == [(col, first_desc)] {
        vec![(col, !first_desc)]
    } else if cur == [(col, !first_desc)] && default != (col, !first_desc) {
        vec![default]
    } else {
        vec![(col, first_desc)]
    }
}

#[cfg(test)]
mod tests {
    use super::next_sorts;

    #[test]
    fn a_plain_click_cycles_and_clears_to_the_default() {
        let d = (2, true); // Processes: CPU descending
        assert_eq!(next_sorts(&[d], 4, true, d, false, false), [(4, true)]);
        assert_eq!(next_sorts(&[(4, true)], 4, true, d, false, false), [(4, false)]);
        assert_eq!(next_sorts(&[(4, false)], 4, true, d, false, false), [d]);
        // the default column itself just flips back and forth
        assert_eq!(next_sorts(&[d], 2, true, d, false, false), [(2, false)]);
        assert_eq!(next_sorts(&[(2, false)], 2, true, d, false, false), [d]);
        // a plain click on a multi-key sort starts over with that one key
        assert_eq!(next_sorts(&[(4, true), (2, true)], 0, false, d, false, false), [(0, false)]);
    }

    #[test]
    fn shift_adds_cycles_and_removes_secondary_keys() {
        let d = (2, true);
        let two = next_sorts(&[d], 4, true, d, true, false);
        assert_eq!(two, [(2, true), (4, true)]);
        let flipped = next_sorts(&two, 4, true, d, true, false);
        assert_eq!(flipped, [(2, true), (4, false)]);
        assert_eq!(next_sorts(&flipped, 4, true, d, true, false), [d]);
        // removing the only key falls back to the default, never to nothing
        assert_eq!(next_sorts(&[(4, false)], 4, true, d, true, false), [d]);
    }

    #[test]
    fn ctrl_click_clears_to_the_default() {
        assert_eq!(next_sorts(&[(4, true), (0, false)], 0, false, (2, true), false, true), [(2, true)]);
    }
}
