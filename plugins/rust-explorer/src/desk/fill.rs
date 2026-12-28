//! Filling the desktop list, by differences on a reload.
use super::*;
use std::cell::RefCell;

thread_local! { static FILLED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) }; } // the names the list was filled with, in order

/// Fills the (non-virtual) desktop list with `n` rows and puts every icon on its saved cell, new ones on free cells.
/// A reload of the same desktop (a folder moved into another, a paste, the poll noticing) only takes out
/// what went and puts in what came: deleting every item and inserting them all again made every icon flash.
pub fn fill(list: HWND, n: usize) {
    layouts::on_first_fill(list);
    let now = names();
    let old = FILLED.take();
    let insert = |i: usize| {
        let mut it: LVITEMW = unsafe { std::mem::zeroed() };
        it.mask = LVIF_TEXT | LVIF_IMAGE;
        it.iItem = i as i32;
        it.pszText = usize::MAX as *mut u16; // LPSTR_TEXTCALLBACKW: text and icon come from LVN_GETDISPINFO
        it.iImage = -1; // I_IMAGECALLBACK
        put(list, LVM_INSERTITEMW, 0, &it as *const _ as isize);
    };
    let have = put(list, LVM_GETITEMCOUNT, 0, 0).max(0) as usize;
    match (have == old.len() && now.len() == n).then(|| edits(&old, &now, 400)).flatten() {
        Some(steps) => for e in steps {
            match e { Edit::Drop(i) => { put(list, LVM_DELETEITEM, i, 0); } Edit::Add(i) => insert(i) }
        },
        None => {
            put(list, LVM_DELETEALLITEMS, 0, 0);
            for i in 0..n { insert(i); }
        }
    }
    FILLED.set(now);
    layout_grid(list, true);
    unsafe { desk_alpha::request_render(list) };
}

