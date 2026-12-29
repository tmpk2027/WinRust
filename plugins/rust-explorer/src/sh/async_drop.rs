//! Drag-and-drop without freezing the window: pathless items (a phone's files, virtual files) and
//! ordinary files alike. The source is asked for an async operation in DragEnter; in Drop the
//! transfer runs on a worker and EndOperation tells the source the real result — a move's
//! originals are deleted by the source only then, never before the copy has landed. A long
//! synchronous drop used to hang this window for the whole copy: the watchdog then killed the
//! desktop as hung and, after repeated tries, fell back to Explorer's own desktop.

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
        unsafe { let _ = op.SetAsyncMode(true); }
    }
}

/// What a finished async drop tells its source: call once, on the worker, with whether the
/// transfer landed. The effect is the one the drop answered with.
pub(crate) type EndOp = Box<dyn FnOnce(bool) + Send>;

/// Begins an async operation on `data` for a transfer the caller runs on a worker (ordinary
/// paths: the paths are already read, only the result has to reach the source). None = the
/// source does not do async drops; the caller still transfers on a worker and answers COPY,
/// so the source never deletes originals under a copy that is still running.
pub(super) fn begin(data: &IDataObject, eff: DROPEFFECT) -> Option<EndOp> {
    let op = data.cast::<IDataObjectAsyncCapability>().ok()?;
    unsafe {
        if !op.GetAsyncMode().map(|m| m.as_bool()).unwrap_or(false) {
            let _ = op.SetAsyncMode(true);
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
        Some(Box::new(move |done: bool| {
            let mut raw_data: *mut c_void = null_mut();
            let hr = CoGetInterfaceAndReleaseStream(raw as *mut c_void, &IDataObject::IID, &mut raw_data);
            if hr.is_ok() && !raw_data.is_null() {
                let data = IDataObject::from_raw(raw_data);
                if let Ok(op) = data.cast::<IDataObjectAsyncCapability>() {
                    let _ = op.EndOperation(if done { S_OK } else { E_FAIL }, None::<&IBindCtx>, if done { eff.0 } else { DROPEFFECT_NONE.0 });
                }
            }
        }))
    }
}

/// Starts the transfer of `data` into `dir` on a worker and returns the effect to answer the drop
/// with. None = the source does not do async drops; the caller transfers where it stands.
pub(super) fn start(main: isize, data: &IDataObject, dir: &PathBuf, allowed: DROPEFFECT) -> Option<DROPEFFECT> {
    let op = data.cast::<IDataObjectAsyncCapability>().ok()?;
    unsafe {
        if !op.GetAsyncMode().map(|m| m.as_bool()).unwrap_or(false) {
            let _ = op.SetAsyncMode(true);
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

/// A source without async drops: still transfer pathless items on a worker (the data object
/// is marshalled there) and answer at once, instead of freezing this window for the copy.
/// The answer is COPY (or NONE when copy is not allowed): the source must not delete
/// originals under a transfer that is still running; a failed transfer says so in a box.
pub(super) fn start_fallback(main: isize, data: &IDataObject, dir: &PathBuf, allowed: DROPEFFECT) -> Option<DROPEFFECT> {
    unsafe {
        let unknown = data.cast::<IUnknown>().ok()?;
        let mut stream_raw: *mut c_void = null_mut();
        if CoMarshalInterThreadInterfaceInStream(&IDataObject::IID, unknown.as_raw(), &mut stream_raw).is_err() || stream_raw.is_null() { return None; }
        let stream = IStream::from_raw(stream_raw);
        let raw = stream.as_raw() as isize;
        std::mem::forget(stream);
        let dir = dir.clone();
        let spawned = std::thread::Builder::new().spawn(move || {
            use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
            let _ = OleInitialize(None);
            let mut raw_data: *mut c_void = null_mut();
            let hr = CoGetInterfaceAndReleaseStream(raw as *mut c_void, &IDataObject::IID, &mut raw_data);
            let done = if hr.is_ok() && !raw_data.is_null() {
                let data = IDataObject::from_raw(raw_data);
                match paste_data_object(HWND(main as *mut c_void), &data, &dir) {
                    Ok(done) => done,
                    Err(e) => { crate::warn(main as *mut c_void, &e.message()); false }
                }
            } else { false };
            if done { let _ = PostMessageW(Some(HWND(main as *mut c_void)), WM_APP, WPARAM(1), LPARAM(0)); }
            OleUninitialize();
        });
        spawned.ok().map(|_| if allowed.0 & DROPEFFECT_COPY.0 != 0 { DROPEFFECT_COPY } else { DROPEFFECT_NONE })
    }
}
