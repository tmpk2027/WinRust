//! The window crosshair: while the button is dragged over another window,
//! that window gets a frame and its process is the answer on release.
use std::ptr::null_mut;
use winapi::{
    shared::windef::{HWND, POINT, RECT},
    um::{
        libloaderapi::GetModuleHandleW,
        wingdi::{CombineRgn, CreateRectRgn, CreateSolidBrush, DeleteObject, RGN_DIFF},
        winuser::*,
    },
};

/// The window under the crosshair and the process that owns it.
#[derive(Clone, Debug)]
pub struct Target {
    pub pid: u32,
    pub title: String,
    /// Screen rectangle of the top-level window, for the frame.
    pub rect: (i32, i32, i32, i32),
}

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..n as usize])
}

/// The top-level window at a screen point, as a process. Our own window, the
/// frame itself and the desktop (Progman/WorkerW) are no target: releasing
/// there cancels instead of selecting Explorer for the desktop icons.
pub fn target_at(x: i32, y: i32, own: HWND, frame: HWND) -> Option<Target> {
    unsafe {
        let hit = WindowFromPoint(POINT { x, y });
        if hit.is_null() {
            return None;
        }
        let root = GetAncestor(hit, GA_ROOT);
        let root = if root.is_null() { hit } else { root };
        if root == own || root == frame || IsWindowVisible(root) == 0 {
            return None;
        }
        if matches!(class_of(root).as_str(), "Progman" | "WorkerW") {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(root, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let mut rc: RECT = std::mem::zeroed();
        if GetWindowRect(root, &mut rc) == 0 || rc.right <= rc.left || rc.bottom <= rc.top {
            return None;
        }
        let mut buf = [0u16; 256];
        let n = GetWindowTextW(root, buf.as_mut_ptr(), buf.len() as i32);
        let title = if n > 0 { String::from_utf16_lossy(&buf[..n as usize]) } else { String::new() };
        Some(Target { pid, title, rect: (rc.left, rc.top, rc.right, rc.bottom) })
    }
}

/// A border-only topmost window: the region is the frame, the middle is not
/// part of the window at all, so it never covers the target.
pub struct Frame {
    hwnd: HWND,
}

impl Frame {
    pub fn new() -> Option<Frame> {
        unsafe {
            static ONCE: std::sync::Once = std::sync::Once::new();
            let class: Vec<u16> = "RTaskMgrPickFrame".encode_utf16().chain([0]).collect();
            ONCE.call_once(|| {
                let mut wc: WNDCLASSW = std::mem::zeroed();
                wc.lpfnWndProc = Some(DefWindowProcW);
                wc.hInstance = GetModuleHandleW(null_mut());
                wc.lpszClassName = class.as_ptr();
                wc.hbrBackground = CreateSolidBrush(0x00D7_7800); // COLORREF is BGR: a strong blue
                RegisterClassW(&wc);
            });
            let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
            let hwnd = CreateWindowExW(style, class.as_ptr(), null_mut(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), GetModuleHandleW(null_mut()), null_mut());
            if hwnd.is_null() {
                return None;
            }
            SetLayeredWindowAttributes(hwnd, 0, 235, LWA_ALPHA);
            Some(Frame { hwnd })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Frames `rect` (screen coordinates) with a border `thick` px wide.
    pub fn show(&self, rect: (i32, i32, i32, i32), thick: i32) {
        let (l, t, r, b) = rect;
        let (w, h) = (r - l, b - t);
        if w <= thick * 2 || h <= thick * 2 {
            return self.hide();
        }
        unsafe {
            let outer = CreateRectRgn(0, 0, w, h);
            let inner = CreateRectRgn(thick, thick, w - thick, h - thick);
            CombineRgn(outer, outer, inner, RGN_DIFF);
            DeleteObject(inner as _);
            SetWindowRgn(self.hwnd, outer, 1); // the system owns the region now
            SetWindowPos(self.hwnd, HWND_TOPMOST, l, t, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }

    pub fn hide(&self) {
        unsafe { ShowWindow(self.hwnd, SW_HIDE) };
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.hwnd) };
    }
}
