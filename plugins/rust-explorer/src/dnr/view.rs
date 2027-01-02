//! DNR F3 viewer: text (UTF-8/UTF-16, lossy) or a hex dump for binary files. Read-only,
//! capped so a huge file never freezes the window; Esc closes, F4 in the viewer edits instead.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use std::io::Read;

const CAP: usize = 2 * 1024 * 1024;

pub(crate) fn decode(bytes: &[u8]) -> Option<String> {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        return Some(String::from_utf16_lossy(&units));
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|b| u16::from_be_bytes([b[0], b[1]])).collect();
        return Some(String::from_utf16_lossy(&units));
    }
    let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if body.iter().take(8192).any(|&b| b == 0) { return None; } // binary: hex instead
    Some(String::from_utf8_lossy(body).into_owned())
}

pub(crate) fn hex_dump(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (i, chunk) in bytes.chunks(16).enumerate() {
        out.push_str(&format!("{:08X}  ", i * 16));
        for j in 0..16 {
            match chunk.get(j) { Some(b) => out.push_str(&format!("{b:02X} ")), None => out.push_str("   ") }
            if j == 7 { out.push(' '); }
        }
        out.push_str(" |");
        for &b in chunk { out.push(if (0x20..0x7F).contains(&b) { b as char } else { '.' }); }
        out.push_str("|\r\n");
    }
    out
}

thread_local! {
    static PATH: RefCell<PathBuf> = const { RefCell::new(PathBuf::new()) };
    static BRUSH: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

pub(crate) unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_SIZE => {
                let edit = GetWindow(h, GW_CHILD);
                if !edit.is_null() { MoveWindow(edit, 0, 0, (lp & 0xFFFF) as i32, ((lp >> 16) & 0xFFFF) as i32, 1); }
                0
            }
            WM_CTLCOLOREDIT => {
                use windows_sys::Win32::Graphics::Gdi::*;
                let dc = wp as HDC;
                SetTextColor(dc, ui::pal().text);
                SetBkColor(dc, ui::listbg());
                if BRUSH.get() == 0 { BRUSH.set(CreateSolidBrush(ui::listbg()) as isize); }
                BRUSH.get()
            }
            WM_CLOSE => { DestroyWindow(h); 0 }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

/// Opens the viewer for `path` (a folder shows its listing instead of failing).
pub(crate) unsafe fn show(parent: HWND, path: &Path) {
    let text = if path.is_dir() {
        let mut lines = vec![path.display().to_string(), String::new()];
        match fs::read_dir(path) {
            Ok(rd) => {
                let mut names: Vec<String> = rd.flatten().map(|e| {
                    let dir = e.metadata().is_ok_and(|m| m.is_dir());
                    format!("{}{}", if dir { "[" } else { "" }, winrust_common::mojibake::display_name(&e.file_name().to_string_lossy())) + if dir { "]" } else { "" }
                }).collect();
                names.sort_by_cached_key(|n| n.to_lowercase());
                lines.extend(names);
            }
            Err(e) => lines.push(e.to_string()),
        }
        lines.join("\r\n")
    } else {
        match fs::File::open(path).and_then(|mut f| { let mut b = Vec::new(); f.by_ref().take(CAP as u64).read_to_end(&mut b).map(|_| b) }) {
            Ok(bytes) => {
                let truncated = bytes.len() >= CAP;
                let mut s = decode(&bytes).unwrap_or_else(|| hex_dump(&bytes[..bytes.len().min(64 * 1024)]));
                if truncated { s.push_str("\r\n…"); }
                s.replace('\n', "\r\n").replace("\r\r\n", "\r\n")
            }
            Err(e) => return warn(parent, &not_opened_text(path, &e.to_string())),
        }
    };
    PATH.set(path.to_path_buf());
    let inst = GetModuleHandleW(ptr::null());
    let p = winrust_common::place::centered(ui::sc(860), ui::sc(620));
    let title = format!("{} — {}", path.file_name().map_or_else(|| path.display().to_string(), |n| winrust_common::mojibake::display_name(&n.to_string_lossy()).into_owned()),
        t!("Просмотр", "View", zh: "查看", tw: "檢視"));
    let win = CreateWindowExW(0, w("RxDnrView").as_ptr(), w(&title).as_ptr(),
        WS_OVERLAPPEDWINDOW, p.x, p.y, p.w, p.h, parent, 0 as _, inst, ptr::null());
    if win.is_null() { return; }
    let edit = CreateWindowExW(0, w("EDIT").as_ptr(), ptr::null(),
        WS_CHILD | WS_VISIBLE | WS_VSCROLL | WS_HSCROLL | ES_MULTILINE as u32 | ES_READONLY as u32 | ES_AUTOVSCROLL as u32,
        0, 0, p.w, p.h, win, 0 as _, inst, ptr::null());
    SendMessageW(edit, WM_SETFONT, ui::kept_font(13, 400, "Consolas") as usize, 1);
    SendMessageW(edit, EM_SETLIMITTEXT, 0, 0);
    SetWindowTextW(edit, w(&text).as_ptr());
    SendMessageW(edit, EM_SETSEL, 0, 0);
    ui::dark_title(win);
    ShowWindow(win, SW_SHOW);
    SetFocus(edit);
    // Esc closes, F4 edits the file instead (viewer stays open behind the editor)
    let mut msg: MSG = std::mem::zeroed();
    while IsWindow(win) != 0 && GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
        if msg.message == WM_KEYDOWN && GetAncestor(msg.hwnd, GA_ROOT) == win {
            if msg.wParam == 0x1B { DestroyWindow(win); break; }
            if msg.wParam == 0x73 {
                let path = PATH.with_borrow(|p| p.clone());
                run_verb(parent, &path, "edit");
                continue;
            }
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    SetForegroundWindow(parent);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decode_text_and_binary() {
        assert_eq!(decode("héllo".as_bytes()).as_deref(), Some("héllo"));
        assert_eq!(decode(&[0xEF, 0xBB, 0xBF, b'a']).as_deref(), Some("a"));
        assert_eq!(decode(&[0xFF, 0xFE, b'a', 0]).as_deref(), Some("a"));
        assert_eq!(decode(&[1, 0, 2]), None);
    }
    #[test]
    fn hex_dump_shape() {
        let s = hex_dump(b"AB\x00");
        assert!(s.starts_with("00000000  41 42 00"), "{s}");
        assert!(s.contains("|AB.|"));
    }
}
