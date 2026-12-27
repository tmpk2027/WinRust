//! Drag-and-drop of items without paths (a phone's files, virtual files) without freezing the window.
//! The source is asked for an async operation in DragEnter; in Drop its data object is marshalled to a
//! worker, the transfer runs there, and EndOperation tells the source the real result — a move's
//! originals are deleted by the source only then, never before the copy has landed.

use std::{ffi::c_void, path::PathBuf, ptr::null_mut};
use windows::{core::*, Win32::{Foundation::*, System::{Com::*, Ole::*}, UI::{Shell::*, WindowsAndMessaging::*}}};
use super::fileop::paste_data_object;

// The windows crate does not expose these two ole32 marshaling helpers; declare them directly.
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoMarshalInterThreadInterfaceInStream(riid: *const GUID, punk: *mut c_void, pp_stm: *mut *mut c_void) -> HRESULT;
    fn CoGetInterfaceAndReleaseStream(p_stm: *mut c_void, iid: *const GUID, ppv: *mut *mut c_void) -> HRESULT;
}

/// In DragEnter: tell the source we may take the drop asynchronously.
pub(super) fn allow(data: &IDataObject) {
    if let Ok(op) = data.cast::<IDataObjectAsyncCapability>() {
        unsafe { let _ = op.SetAsyncMode(BOOL(1)); }
    }
}

/// Starts the transfer of `data` into `dir` on a worker and returns the effect to answer the drop
/// with. None = the source does not do async drops; the caller transfers where it stands.
pub(super) fn start(main: isize, data: &IDataObject, dir: &PathBuf, allowed: DROPEFFECT) -> Option<DROPEFFECT> {
    let op = data.cast::<IDataObjectAsyncCapability>().ok()?;
    unsafe {
        if !op.GetAsyncMode().map(|m| m.as_bool()).unwrap_or(false) {
            let _ = op.SetAsyncMode(BOOL(1));
            if !op.GetAsyncMode().map(|m| m.as_bool()).unwrap_or(false) { return None; }
        }
        // Marshal before StartOperation: once started, the source waits for EndOperation.
        let unknown = data.cast::<IUnknown>().ok()?;
        let mut stream_raw: *mut c_void = null_mut();
        if CoMarshalInterThreadInterfaceInStream(&IDataObject::IID, unknown.as_raw(), &mut stream_raw).is_err() || stream_raw.is_null() { return None; }
        let stream = IStream::from_raw(stream_raw);
        if op.StartOperation(None::<&IBindCtx>).is_err() { return None; }
        let raw = stream.as_raw() as isize;
        std::mem::forget(stream); // the worker owns it now (CoGetInterfaceAndReleaseStream releases it)
        let eff = if allowed.0 & DROPEFFECT_COPY.0 != 0 { DROPEFFECT_COPY } else { DROPEFFECT(allowed.0 & DROPEFFECT_MOVE.0) };
        let dir = dir.clone();
        let spawned = std::thread::Builder::new().spawn(move || {
            use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
            let _ = OleInitialize(None);
            let mut raw_data: *mut c_void = null_mut();
            let unmarshal_hr = CoGetInterfaceAndReleaseStream(raw as *mut c_void, &IDataObject::IID, &mut raw_data);
            let data: Result<IDataObject> = if unmarshal_hr.is_ok() && !raw_data.is_null() { Ok(IDataObject::from_raw(raw_data)) } else { Err(Error::from_hresult(unmarshal_hr)) };
            let (hr, done) = match &data {
                Ok(data) => match paste_data_object(HWND(main as *mut c_void), data, &dir) {
                    Ok(done) => (S_OK, done),
                    Err(e) => {
                        crate::warn(main as *mut c_void, &e.message());
                        (e.code(), false)
                    }
                },
                Err(e) => (e.code(), false),
            };
            // The source hears the real result only now: a move deletes its originals on this word.
            if let Ok(op) = data.as_ref().map_err(|e| e.clone()).and_then(|d| d.cast::<IDataObjectAsyncCapability>()) {
                let _ = op.EndOperation(hr, None::<&IBindCtx>, if done { eff.0 } else { DROPEFFECT_NONE.0 });
            }
            if done {
                // WPARAM(1): the UI thread records the unsupported undo and reloads (WM_APP).
                let _ = PostMessageW(Some(HWND(main as *mut c_void)), WM_APP, WPARAM(1), LPARAM(0));
            }
            OleUninitialize();
        });
        match spawned {
            Ok(_) => Some(eff),
            Err(_) => {
                // The stream leaks with the failed spawn; end the operation so the source is not left waiting.
                let _ = op.EndOperation(E_FAIL, None::<&IBindCtx>, DROPEFFECT_NONE.0);
                Some(DROPEFFECT_NONE)
            }
        }
    }
}
