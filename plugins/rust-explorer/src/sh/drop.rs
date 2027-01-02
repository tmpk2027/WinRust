use std::{ffi::c_void, path::{Path, PathBuf}};
use windows::{core::*, Win32::{Foundation::*, System::{Com::*, Ole::*, SystemServices::{MK_RBUTTON, MODIFIERKEYS_FLAGS}}, UI::{Shell::*, WindowsAndMessaging::*}}};
use super::{async_drop, fileop::{has_shell_items, has_virtual_files}, drop_util::{DropAt, handle_right_drop, hdrop_paths, right_menu, takes_files, open_with_files, create_shortcut}};

#[implement(IDropTarget)]
struct DropT { main: isize, own: isize, dragged: std::cell::RefCell<Vec<PathBuf>>, pin: std::cell::Cell<bool>, pin_ok: std::cell::Cell<bool>, lit: std::cell::Cell<isize>, right: std::cell::Cell<bool>, helper: Option<IDropTargetHelper>, virtual_files: std::cell::Cell<bool>, last_offer: std::cell::Cell<Option<(i32, i32, u32, u32, u32)>> }

pub(super) fn transfer(keys: MODIFIERKEYS_FLAGS, allowed: DROPEFFECT, paths: &[PathBuf], to: &std::path::Path) -> DROPEFFECT { DROPEFFECT(crate::drop_effect::choose(keys.0, allowed.0, paths, to)) }

/// What a drop onto `to` really has to do: nothing for a folder onto itself, or a move into the folder it is in.
pub(super) fn to_do(paths: Vec<PathBuf>, to: &std::path::Path, copy: bool) -> Vec<PathBuf> { paths.into_iter().filter(|p| !to.starts_with(p) && (copy || p.parent() != Some(to))).collect() }

impl DropT {
    /// The folder a drop at screen point `pt` goes into, lighting what the pointer is over (#187): a folder of the
    /// left pane, a folder row (or desktop icon), else the folder shown.
    fn target(&self, pt: &POINTL) -> Option<DropAt> {
        use windows_sys::Win32::{Foundation::POINT, Graphics::Gdi::ScreenToClient};
        let mut p = POINT { x: pt.x, y: pt.y };
        let nav = crate::ui::nav_window();
        if self.own == nav {
            unsafe { ScreenToClient(nav as _, &mut p) };
            // a folder dropped on an empty part of the pane is pinned to Quick access, like Explorer
            if let Some(h) = crate::ui::nav_at(p.y).filter(|(_, path)| !crate::ui::command_row(path)) {
                self.pin.set(false);
                crate::ui::nav_pin_hot(false);
                crate::ui::nav_hot(h.0 as i32);
                return (!crate::this_pc(&h.1)).then_some(DropAt::Folder(h.1));
            }
            let pin = self.pin_ok.get() && crate::ui::nav_pin_zone(p.y);
            self.pin.set(pin);
            crate::ui::nav_hot(-1);
            crate::ui::nav_pin_hot(pin);
            return None;
        }
        self.pin.set(false);
        let list = crate::ST.with_borrow(|st| st.list);
        unsafe { ScreenToClient(list, &mut p) };
        let mut ht: crate::LVHITTESTINFO = unsafe { std::mem::zeroed() };
        ht.pt = p;
        let i = crate::put(list, crate::LVM_HITTEST, 0, &mut ht as *mut _ as isize);
        let row = crate::ST.with_borrow(|st| {
            let r = usize::try_from(i).ok().and_then(|i| st.rows.get(i)).filter(|r| !r.hdr && (r.dir || r.name == crate::BIN || takes_files(Path::new(&r.name))))?;
            let p = crate::exact::row_path(&st.dir, &r.name);
            Some(if r.name == crate::BIN { DropAt::Bin(p) } else if r.dir { DropAt::Folder(p) } else { DropAt::File(p) })
        });
        // an item that is being dragged is no target for itself
        let row = row.filter(|d| !self.dragged.borrow().iter().any(|p| p == d.path()));
        self.light(if row.is_some() { i } else { -1 });
        // a desktop box takes the drop; the Recycle Bin icon inside a box still recycles
        if crate::desk() && !matches!(row, Some(DropAt::Bin(_))) {
            if let Some(dest) = crate::desktop::folderbox::box_drop_dest((p.x, p.y)) { self.light(-1); return Some(DropAt::Folder(dest)); }
        }
        // nothing can be dropped into an archive, nor beside search hits: they are in many folders
        if crate::in_zip() || (row.is_none() && crate::ui::searching()) { return None; }
        row.or_else(|| { let dir = crate::cur_dir(); (!crate::this_pc(&dir)).then_some(DropAt::Folder(dir)) })
    }

    fn light(&self, i: isize) {
        let old = self.lit.replace(i);
        if old == i { return; }
        let list = crate::ST.with_borrow(|st| st.list);
        for (row, state) in [(old, 0), (i, crate::LVIS_DROPHILITED)] {
            if row < 0 { continue; }
            let mut it: crate::LVITEMW = unsafe { std::mem::zeroed() };
            it.stateMask = crate::LVIS_DROPHILITED; it.state = state;
            crate::put(list, crate::LVM_SETITEMSTATE, row as usize, &it as *const _ as isize);
            if !crate::desk() { crate::put(list, crate::LVM_REDRAWITEMS, row as usize, row); } // desktop: set_drop_lit paints, a native redraw renders twice
        }
        if crate::desk() { unsafe { crate::desk_alpha::set_drop_lit(list, old, i) }; }
    }

    fn unlight(&self) { if self.own == crate::ui::nav_window() { crate::ui::nav_hot(-1); crate::ui::nav_pin_hot(false); } else { self.light(-1); } }

    unsafe fn offer(&self, k: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) {
        if let Some((x, y, keys, allowed, eff)) = self.last_offer.get() { // OLE repeats DragOver at one point: same answer
            if (x, y, keys, allowed) == (pt.x, pt.y, k.0, unsafe { (*e).0 }) { unsafe { *e = DROPEFFECT(eff) }; return; }
        }
        let (keys, allowed) = (k.0, unsafe { (*e).0 });
        let to = self.target(pt);
        unsafe {
            *e = if self.pin.get() {
                DROPEFFECT_LINK
            } else {
            match to {
                None => DROPEFFECT_NONE,
                Some(DropAt::Bin(_)) => if self.dragged.borrow().is_empty() { DROPEFFECT_NONE } else { DROPEFFECT(DROPEFFECT_MOVE.0 & (*e).0) },
                Some(DropAt::File(_)) => {
                    if self.dragged.borrow().is_empty() { DROPEFFECT_NONE }
                    else if (*e).0 & DROPEFFECT_LINK.0 != 0 { DROPEFFECT_LINK }
                    else { DROPEFFECT(DROPEFFECT_COPY.0 & (*e).0) }
                }
                Some(DropAt::Folder(to)) => {
                    let link = DROPEFFECT(crate::drop_effect::shortcut(k.0, (*e).0));
                    if self.virtual_files.get() { DROPEFFECT(DROPEFFECT_COPY.0 & (*e).0) }
                    else if link != DROPEFFECT_NONE { link } else { transfer(k, *e, &self.dragged.borrow(), &to) }
                }
                }
            }
        };
        self.last_offer.set(Some((pt.x, pt.y, keys, allowed, unsafe { (*e).0 })));
    }
    fn notify_drop(&self, o: &Ref<'_, IDataObject>, pt: &POINTL, eff: DROPEFFECT) {
        if let (Some(h), Ok(obj)) = (&self.helper, o.ok()) { let p = POINT { x: pt.x, y: pt.y }; unsafe { let _ = h.Drop(obj, &p, eff); } }
    }
}

impl IDropTarget_Impl for DropT_Impl {
    fn DragEnter(&self, o: Ref<'_, IDataObject>, k: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        let paths = o.ok().and_then(hdrop_paths).unwrap_or_default();
        self.pin_ok.set(!paths.is_empty() && paths.iter().all(|p| p.is_dir()));
        self.virtual_files.set(paths.is_empty() && o.ok().is_ok_and(|d| has_virtual_files(d) || has_shell_items(d) || crate::desktop::boxdrop::has_box_data(d)));
        if let Ok(obj) = o.ok() { async_drop::allow(obj); } // every drop may land asynchronously: a long copy must not freeze this window
        *self.dragged.borrow_mut() = paths;
        self.right.set(k.contains(MK_RBUTTON));
        self.last_offer.set(None);
        unsafe {
            self.offer(k, pt, e);
            if let (Some(h), Ok(obj)) = (&self.helper, o.ok()) {
                let p = POINT { x: pt.x, y: pt.y };
                let _ = h.DragEnter(HWND(self.own as *mut c_void), obj, &p, *e);
            }
        }
        Ok(())
    }
    fn DragOver(&self, k: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        if crate::desk::dragging() && self.own == crate::ST.with_borrow(|st| st.list as isize) { crate::desk::drag_update_preview_at((pt.x, pt.y)); } else if crate::desk() && self.own == crate::ST.with_borrow(|st| st.list as isize) { crate::desk::set_drop_lit(crate::ST.with_borrow(|st| st.list), Some((pt.x, pt.y))); }
        unsafe {
            self.offer(k, pt, e);
            if let Some(h) = &self.helper { let p = POINT { x: pt.x, y: pt.y }; let _ = h.DragOver(&p, *e); }
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.last_offer.set(None);
        self.unlight();
        if crate::desk() { crate::desk::set_drop_lit(crate::ST.with_borrow(|st| st.list), None); }
        if crate::desk::dragging() {
            let list = crate::ST.with_borrow(|st| st.list);
            if self.own == list as isize { crate::desk::hide_preview_ghost(list); }
        }
        if let Some(h) = &self.helper { unsafe { let _ = h.DragLeave(); } }
        Ok(())
    }
    fn Drop(&self, o: Ref<'_, IDataObject>, k: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        let allowed = unsafe { *e };
        unsafe { *e = DROPEFFECT_NONE };
        let to = self.target(pt);
        let pin = self.pin.get();
        self.unlight(); if crate::desk() { crate::desk::set_drop_lit(crate::ST.with_borrow(|st| st.list), None); }
        if pin {
            // dropped on the pane's empty part: pin the folders to Quick access, nothing is moved or copied
            let paths = hdrop_paths(o.ok()?)?;
            let hwnd = self.main as *mut c_void;
            for p in paths.iter().filter(|p| p.is_dir()) {
                crate::menus::edit_pin(hwnd, p, crate::pins::Action::Pin);
            }
            unsafe { *e = DROPEFFECT_LINK };
            self.notify_drop(&o, pt, DROPEFFECT_LINK);
            return Ok(());
        }
        if crate::desk::dragging() {
            // desktop icons dropped back on the desktop: a move of the icons, not of the files (the dragger finishes it)
            crate::desk::dropped_here((pt.x, pt.y));
            unsafe { *e = DROPEFFECT_NONE };
            self.notify_drop(&o, pt, DROPEFFECT_NONE);
            return Ok(());
        }
        let Some(to) = to else {
            unsafe { *e = DROPEFFECT_NONE };
            self.notify_drop(&o, pt, DROPEFFECT_NONE);
            return Ok(());
        };
        let mut chosen = None;
        if self.right.get() {
            if matches!(to, DropAt::Folder(_)) && !self.dragged.borrow().is_empty() && !from_bin(&self.dragged.borrow()) {
                // our own menu, then the transfer on a worker (the shell's menu copied in place)
                self.notify_drop(&o, pt, DROPEFFECT_COPY);
                match right_menu(self.main, pt, allowed) {
                    Some(eff) => chosen = Some(eff),
                    None => { self.notify_drop(&o, pt, DROPEFFECT_NONE); return Ok(()); }
                }
            } else if let Some(res) = handle_right_drop(self.main, o.ok()?, &self.dragged.borrow(), pt, allowed, &to, |eff| self.notify_drop(&o, pt, eff)) {
                unsafe { *e = res? };
                return Ok(());
            }
        }
        let paths = o.ok().and_then(hdrop_paths).unwrap_or_default();
        if crate::desk() && !paths.is_empty() { crate::desktop::folderbox::assign_dropped_group((pt.x, pt.y), &paths); }
        if paths.is_empty() {
            // a browser link / dragged picture / text: saved as a real file
            if let DropAt::Folder(dir) = &to {
                if let Some(saved) = o.ok().ok().and_then(|d| crate::desktop::boxdrop::save_data_object(self.main, d, dir)) {
                    let eff = if !saved { DROPEFFECT_NONE } else if allowed.0 & DROPEFFECT_COPY.0 != 0 { DROPEFFECT_COPY } else { DROPEFFECT(allowed.0 & DROPEFFECT_MOVE.0) };
                    unsafe { *e = eff };
                    self.notify_drop(&o, pt, eff);
                    if saved { unsafe { let _ = PostMessageW(Some(HWND(self.main as *mut c_void)), crate::WM_APP, WPARAM(0), LPARAM(0)); } }
                    return Ok(());
                }
            }
            // pathless items, on a worker either way
            if let DropAt::Folder(dir) = &to {
                let eff = async_drop::start(self.main, o.ok()?, dir, allowed)
                    .or_else(|| async_drop::start_fallback(self.main, o.ok().ok()?, dir, allowed))
                    .unwrap_or(DROPEFFECT_NONE);
                unsafe { *e = eff };
                self.notify_drop(&o, pt, eff);
                return Ok(());
            }
        }
        let (to, bin) = match to {
            DropAt::File(target) => {
                if paths.is_empty() {
                    self.notify_drop(&o, pt, DROPEFFECT_NONE);
                } else {
                    open_with_files(HWND(self.main as *mut c_void), &target, &paths);
                    let eff = DROPEFFECT(DROPEFFECT_LINK.0 & allowed.0);
                    unsafe { *e = eff };
                    self.notify_drop(&o, pt, eff);
                }
                return Ok(());
            }
            DropAt::Bin(p) => (p, true),
            DropAt::Folder(p) => (p, false),
        };
        if bin {
            // onto the Recycle Bin icon: into the bin, undoable, like Explorer
            if paths.is_empty() || allowed.0 & DROPEFFECT_MOVE.0 == 0 {
                self.notify_drop(&o, pt, DROPEFFECT_NONE);
                return Ok(());
            }
            self.notify_drop(&o, pt, DROPEFFECT_MOVE);
            // on a worker; without an async source the answer is NONE (deletes nothing)
            let end = o.ok().ok().and_then(|d| async_drop::begin(d, DROPEFFECT_MOVE));
            let async_op = end.is_some();
            if crate::start_drop_bin(self.main as *mut c_void, &paths, &to, end) {
                if async_op { unsafe { *e = DROPEFFECT_MOVE }; }
            }
            return Ok(());
        }
        if from_bin(&paths) {
            unsafe { *e = DROPEFFECT_NONE }; // the source must not delete anything
            self.notify_drop(&o, pt, DROPEFFECT_NONE);
            let end = o.ok().ok().and_then(|d| async_drop::begin(d, DROPEFFECT_NONE));
            if !crate::start_drop_restore(self.main as *mut c_void, &paths, &to, end) { return Err(E_FAIL.into()); }
            return Ok(());
        }
        if chosen == Some(DROPEFFECT_LINK) || (chosen.is_none() && crate::drop_effect::shortcut(k.0, allowed.0) == DROPEFFECT_LINK.0) {
            if paths.is_empty() {
                self.notify_drop(&o, pt, DROPEFFECT_NONE);
                return Ok(());
            }
            let mut made = false;
            for p in &paths {
                match create_shortcut(p, &to) {
                    Ok(_) => made = true,
                    Err(e) => crate::warn(self.main as *mut c_void, &e),
                }
            }
            if made {
                unsafe { *e = DROPEFFECT_LINK };
                self.notify_drop(&o, pt, DROPEFFECT_LINK);
                unsafe { let _ = PostMessageW(Some(HWND(self.main as *mut c_void)), crate::WM_APP, WPARAM(0), LPARAM(0)); }
            } else {
                self.notify_drop(&o, pt, DROPEFFECT_NONE);
            }
            return Ok(());
        }
        let eff = chosen.unwrap_or_else(|| transfer(k, allowed, &paths, &to));
        let copy = eff == DROPEFFECT_COPY;
        let paths = to_do(paths, &to, copy);
        if paths.is_empty() || eff == DROPEFFECT_NONE {
            unsafe { *e = DROPEFFECT_NONE };
            self.notify_drop(&o, pt, DROPEFFECT_NONE);
            return Ok(());
        }
        self.notify_drop(&o, pt, eff);
        // On a worker however long it takes (window usable; watchdog sees no hung desktop).
        // Without an async source the answer is COPY/NONE, never MOVE: originals must not
        // be deleted under a running copy; the worker's move removes them once landed.
        let end = o.ok().ok().and_then(|d| async_drop::begin(d, eff));
        let async_op = end.is_some();
        if crate::start_drop_paste(self.main as *mut c_void, !copy, &paths, &to, 0, end) {
            unsafe { *e = if async_op || copy { eff } else { DROPEFFECT(allowed.0 & DROPEFFECT_COPY.0) } };
        }
        Ok(())
    }
}


/// The dragged files are items of the Recycle Bin.
pub(super) fn from_bin(paths: &[PathBuf]) -> bool { paths.iter().all(|p| crate::recycle::bin_item(p).is_some()) }


pub fn register_drop(list: *mut c_void, main: isize) -> Result<()> {
    let helper = unsafe { CoCreateInstance::<_, IDropTargetHelper>(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok() };
    let t: IDropTarget = DropT { main, own: list as isize, dragged: Default::default(), pin: Default::default(), pin_ok: Default::default(), lit: std::cell::Cell::new(-1), right: Default::default(), helper, virtual_files: Default::default(), last_offer: Default::default() }.into();
    unsafe { RegisterDragDrop(HWND(list), &t) }
}

