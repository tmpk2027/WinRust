//! DeskBox-style desk widgets, own code (DeskBox is GPL: ideas only): the to-do pill opens a real
//! checklist (add / tick / delete, saved to topbar-todo.txt), a sticky-note pill edits
//! topbar-note.txt, the weather and music pills open menus with the real state and controls, and
//! every life pill can fold into one capsule pill (and back) for a quiet bar. Desktop groups keep
//! their own all-collapse in the desktop menu; this is the widget half of the same idea.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) fn note_file() -> PathBuf { crate::appdata_file("topbar-note.txt") }
fn capsule_file() -> PathBuf { crate::appdata_file("topbar-widget-capsule.txt") }

// to-dos: one line each, `[x]`/`✓`/`done:` is done, `#` is a comment

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Todo { pub done: bool, pub text: String }

pub(super) fn parse_todos(s: &str) -> Vec<Todo> {
    s.lines().filter_map(|l| {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') { return None; }
        let (done, text) = if let Some(t) = l.strip_prefix("[x]").or_else(|| l.strip_prefix("[X]")).or_else(|| l.strip_prefix('✓')) {
            (true, t.trim())
        } else if l.to_ascii_lowercase().starts_with("done:") {
            (true, l[5..].trim())
        } else if let Some(t) = l.strip_prefix("[ ]") {
            (false, t.trim())
        } else {
            (false, l)
        };
        (!text.is_empty()).then(|| Todo { done, text: text.to_string() })
    }).collect()
}

fn render_todos(items: &[Todo]) -> String {
    items.iter().map(|t| if t.done { format!("[x] {}\n", t.text) } else { format!("{}\n", t.text) }).collect()
}

/// None: the file is there but unreadable, so it must not be replaced by a shorter list.
fn load_todos() -> Option<Vec<Todo>> {
    match std::fs::read_to_string(super::life::todo_file()) {
        Ok(s) => Some(parse_todos(&s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Vec::new()),
        Err(_) => None,
    }
}

fn save_todos(items: &[Todo]) -> bool { winrust_common::style::write_atomic_bytes(&super::life::todo_file(), render_todos(items).as_bytes()).is_ok() }

fn todo_change(cx: i32, f: impl FnOnce(&mut Vec<Todo>)) {
    match load_todos() {
        Some(mut items) => { f(&mut items); if !save_todos(&items) { save_failed(); } }
        None => save_failed(),
    }
    super::poll();
    todo_menu(cx); // reopen on the fresh list: ticking several in a row stays one flow
}

fn save_failed() { crate::island::toast(t!("保存失败，文件没有改动", "Could not save; the file was left unchanged", zh: "保存失败，文件没有改动", tw: "儲存失敗，檔案沒有改動", es: "No se pudo guardar; el archivo no cambió", uk: "Не вдалося зберегти; файл не змінено")); }

/// The checklist menu: click a row to tick/untick it, its × deletes it, then add / open file / capsule.
pub(crate) fn todo_menu(cx: i32) {
    let items = load_todos().unwrap_or_default();
    let mut rows: Vec<crate::fly::MItem> = items.iter().map(|t| {
        crate::fly::MItem::new(format!("{} {}", if t.done { "☑" } else { "☐" }, t.text)).closable()
    }).collect();
    if rows.is_empty() {
        rows.push(crate::fly::MItem::head(t!("暂无待办", "No to-dos yet", zh: "暂无待办", tw: "暫無待辦", es: "Sin tareas", uk: "Завдань ще немає")));
    }
    let n = items.len();
    rows.push(crate::fly::MItem::new(t!("＋ 新增待办…", "＋ Add a to-do…", zh: "＋ 新增待办…", tw: "＋ 新增待辦…", es: "＋ Añadir tarea…", uk: "＋ Додати завдання…")).sep());
    rows.push(crate::fly::MItem::new(t!("打开清单文件", "Open the list file", zh: "打开清单文件", tw: "開啟清單檔案", es: "Abrir el archivo", uk: "Відкрити файл списку")));
    rows.push(capsule_row());
    crate::fly::menu(cx, None, rows, move |i| {
        if i < n {
            todo_change(cx, |v| if let Some(t) = v.get_mut(i) { t.done = !t.done; });
        } else if i == n + usize::from(n == 0) {
            if let Some(text) = edit_text(t!("新增待办", "Add a to-do", zh: "新增待办", tw: "新增待辦", es: "Añadir tarea", uk: "Додати завдання"), "", false) {
                let text = text.trim().to_string();
                if !text.is_empty() { todo_change(cx, |v| v.push(Todo { done: false, text })); }
            }
        } else if i == n + usize::from(n == 0) + 1 {
            super::open_life_file(false);
        } else {
            set_capsule(true);
        }
    });
    crate::fly::menu_closer(move |i| { if i < n { todo_change(cx, |v| { if i < v.len() { v.remove(i); } }); } });
}

// sticky note: topbar-note.txt, the pill shows its first line; read at most once in
// 5 s, like the to-do/countdown pills (the bar polls every second)
pub(super) fn note_text() -> String {
    static LAST: std::sync::Mutex<Option<(std::time::Instant, String)>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((at, s)) = &*last && at.elapsed() < std::time::Duration::from_secs(5) { return s.clone(); }
    let first = note_first();
    let s = if first.is_empty() { "✎ –".into() } else { format!("✎ {}", truncate(&first, 14)) };
    *last = Some((std::time::Instant::now(), s.clone())); s
}

pub(crate) fn note_first() -> String {
    std::fs::read_to_string(note_file()).unwrap_or_default().lines().map(str::trim)
        .find(|l| !l.is_empty()).unwrap_or("").to_string()
}

fn truncate(s: &str, max: usize) -> String { if s.chars().count() <= max { s.to_string() } else { s.chars().take(max).collect::<String>() + "…" } }

pub(crate) fn note_menu(cx: i32) {
    let cur = std::fs::read_to_string(note_file()).unwrap_or_default();
    let head = if cur.trim().is_empty() {
        t!("便签是空的", "The note is empty", zh: "便签是空的", tw: "便籤是空的", es: "La nota está vacía", uk: "Нотатка порожня").to_string()
    } else {
        truncate(cur.trim().lines().next().unwrap_or(""), 40)
    };
    let rows = vec![
        crate::fly::MItem::head(head),
        crate::fly::MItem::new(t!("编辑便签…", "Edit the note…", zh: "编辑便签…", tw: "編輯便籤…", es: "Editar la nota…", uk: "Редагувати нотатку…")),
        crate::fly::MItem::new(t!("清空便签", "Clear the note", zh: "清空便签", tw: "清空便籤", es: "Vaciar la nota", uk: "Очистити нотатку")),
        crate::fly::MItem::new(t!("打开便签文件", "Open the note file", zh: "打开便签文件", tw: "開啟便籤檔案", es: "Abrir el archivo", uk: "Відкрити файл нотатки")),
        capsule_row(),
    ];
    crate::fly::menu(cx, None, rows, move |i| match i {
        1 => {
            if let Some(text) = edit_text(t!("便签", "Sticky note", zh: "便签", tw: "便籤", es: "Nota", uk: "Нотатка"), &cur, true) {
                if winrust_common::style::write_atomic_bytes(&note_file(), text.as_bytes()).is_err() { save_failed(); }
                super::poll();
            }
        }
        2 => { let _ = winrust_common::style::write_atomic_bytes(&note_file(), b""); super::poll(); }
        3 => { if !note_file().exists() { let _ = std::fs::write(note_file(), ""); }
            unsafe { crate::open(&crate::wide(&note_file().to_string_lossy())) }; }
        _ => set_capsule(true),
    });
}

// weather / music menus: the real state, failures said out loud

pub(crate) fn weather_menu(cx: i32) {
    let (city, text, ok) = super::life::weather_state();
    let head = if city.is_empty() {
        t!("还没设置城市", "No city set yet", zh: "还没设置城市", tw: "還沒設定城市", es: "Sin ciudad", uk: "Місто ще не вказано").to_string()
    } else if ok {
        format!("{city} · {text}")
    } else if text.contains('–') || text.contains('!') {
        tf!("{city} · 获取失败（网络或城市名不对）", "{city} · fetch failed (network or city name)", zh: "{city} · 获取失败（网络或城市名不对）", tw: "{city} · 取得失敗（網路或城市名不對）", es: "{city} · error al obtener datos", uk: "{city} · не вдалося отримати дані")
    } else {
        tf!("{city} · {text}（上次数据，刷新失败）", "{city} · {text} (last data; refresh failed)", zh: "{city} · {text}（上次数据，刷新失败）", tw: "{city} · {text}（上次資料，重新整理失敗）", es: "{city} · {text} (dato anterior; error al actualizar)", uk: "{city} · {text} (попередні дані; оновлення не вдалося)")
    };
    let rows = vec![
        crate::fly::MItem::head(head),
        crate::fly::MItem::new(t!("立即刷新", "Refresh now", zh: "立即刷新", tw: "立即重新整理", es: "Actualizar ahora", uk: "Оновити зараз")),
        crate::fly::MItem::new(t!("设置城市…", "Set the city…", zh: "设置城市…", tw: "設定城市…", es: "Elegir ciudad…", uk: "Вказати місто…")),
        capsule_row(),
    ];
    crate::fly::menu(cx, None, rows, move |i| match i {
        1 => { super::life::weather_refresh(); super::poll(); }
        2 => {
            if let Some(text) = edit_text(t!("城市（或 纬度,经度）", "City (or lat,lon)", zh: "城市（或 纬度,经度）", tw: "城市（或 緯度,經度）", es: "Ciudad (o lat,lon)", uk: "Місто (або широта,довгота)"), &city, false) {
                let text = text.trim();
                if !text.is_empty() {
                    if winrust_common::style::write_atomic_bytes(&super::life::weather_file(), format!("{text}\n").as_bytes()).is_err() { save_failed(); }
                    super::life::weather_refresh();
                    super::poll();
                }
            }
        }
        _ => set_capsule(true),
    });
}

pub(super) fn music_text() -> String {
    static BUSY: AtomicBool = AtomicBool::new(false);
    static AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let due = AT.lock().unwrap().is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(2));
    if due {
        *AT.lock().unwrap() = Some(std::time::Instant::now());
        crate::shared::spawn_one(&BUSY, crate::quick::read_media);
    }
    match crate::quick::MEDIA.lock().ok().and_then(|m| m.clone()) {
        Some(m) if !m.title.is_empty() => format!("{} {}", if m.playing { "♪" } else { "⏸" }, truncate(&m.title, 16)),
        _ => "♪ –".into(),
    }
}

pub(crate) fn music_menu(cx: i32) {
    let m = crate::quick::MEDIA.lock().ok().and_then(|m| m.clone());
    let (head, playing) = match &m {
        Some(m) if !m.title.is_empty() => (if m.artist.is_empty() { m.title.clone() } else { format!("{} — {}", m.title, m.artist) }, m.playing),
        _ => (t!("没有正在播放的音乐", "Nothing is playing", zh: "没有正在播放的音乐", tw: "沒有正在播放的音樂", es: "Nada en reproducción", uk: "Нічого не грає").to_string(), false),
    };
    let rows = vec![
        crate::fly::MItem::head(truncate(&head, 48)),
        crate::fly::MItem::new(t!("⏮ 上一首", "⏮ Previous", zh: "⏮ 上一首", tw: "⏮ 上一首", es: "⏮ Anterior", uk: "⏮ Попередній")),
        crate::fly::MItem::new(if playing {
            t!("⏸ 暂停", "⏸ Pause", zh: "⏸ 暂停", tw: "⏸ 暫停", es: "⏸ Pausa", uk: "⏸ Пауза")
        } else {
            t!("▶ 播放", "▶ Play", zh: "▶ 播放", tw: "▶ 播放", es: "▶ Reproducir", uk: "▶ Грати")
        }),
        crate::fly::MItem::new(t!("⏭ 下一首", "⏭ Next", zh: "⏭ 下一首", tw: "⏭ 下一首", es: "⏭ Siguiente", uk: "⏭ Наступний")),
        crate::fly::MItem::new(t!("⏹ 停止", "⏹ Stop", zh: "⏹ 停止", tw: "⏹ 停止", es: "⏹ Detener", uk: "⏹ Стоп")),
        capsule_row(),
    ];
    crate::fly::menu(cx, None, rows, move |i| {
        // the same SMTC session the island drives: real play/pause/skip, never a fake state
        match i {
            1 => crate::quick::media(0),
            2 => crate::quick::media(1),
            3 => crate::quick::media(2),
            4 => crate::quick::media(3),
            _ => { set_capsule(true); return; }
        }
        super::poll();
        music_menu(cx);
    });
}

// capsule: all life pills fold into one, one click unfolds

fn capsule_row() -> crate::fly::MItem {
    crate::fly::MItem::new(t!("收成胶囊（桌面组件）", "Fold into a capsule (desk widgets)", zh: "收成胶囊（桌面组件）", tw: "收成膠囊（桌面小工具）", es: "Plegar en cápsula", uk: "Згорнути в капсулу")).sep()
}

static CAPSULE: std::sync::OnceLock<AtomicBool> = std::sync::OnceLock::new();
fn capsule_flag() -> &'static AtomicBool {
    CAPSULE.get_or_init(|| AtomicBool::new(std::fs::read_to_string(capsule_file()).is_ok_and(|s| s.trim() == "1")))
}
pub(super) fn capsule_on() -> bool { capsule_flag().load(Ordering::Relaxed) }

pub(crate) fn set_capsule(on: bool) {
    capsule_flag().store(on, Ordering::Relaxed);
    let _ = winrust_common::style::write_atomic_bytes(&capsule_file(), if on { b"1" } else { b"0" });
    super::poll();
    unsafe { crate::invalidate_widgets(crate::BAR.load(Relaxed) as HWND) };
}

/// The folded pill: what waits inside, at a glance (open to-dos, weather, a playing track).
pub(super) fn capsule_text(todo: &str, weather: &str, music: bool) -> String {
    let mut s = format!("⧉ {todo}");
    if !weather.is_empty() { s.push_str(&format!(" · {weather}")); }
    if music { s.push_str(" · ♪"); }
    s
}

// a small modal text editor (native EDIT: IME, selection and undo are Windows' own)

struct EditState { title: String, initial: String, multi: bool, out: Option<String> }

unsafe extern "system" fn edit_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    const EDIT_ID: i32 = 201;
    if msg == WM_INITDIALOG {
        SetWindowLongPtrW(h, GWLP_USERDATA, lp);
        let st = &*(lp as *const EditState);
        let (w, hh) = if st.multi { (440, 300) } else { (380, 150) };
        let mut point = zeroed();
        GetCursorPos(&mut point);
        SetWindowPos(h, HWND_TOPMOST, point.x - w / 2, (point.y - hh - 24).max(0), w, hh, 0);
        SetWindowTextW(h, crate::wide(&st.title).as_ptr());
        let style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | if st.multi { 0x0004 | 0x0040 | 0x1000 | WS_VSCROLL } else { 0x0080 };
        let edit = CreateWindowExW(0, crate::wide("EDIT").as_ptr(), crate::wide(&st.initial.replace('\n', "\r\n")).as_ptr(),
            style, 16, 16, w - 32, hh - 76, h, EDIT_ID as HMENU, GetModuleHandleW(null()), null());
        for (id, label, x) in [(IDCANCEL, t!("取消", "Cancel", zh: "取消", tw: "取消", es: "Cancelar", uk: "Скасувати"), w - 196),
            (IDOK, t!("保存", "Save", zh: "保存", tw: "儲存", es: "Guardar", uk: "Зберегти"), w - 104)] {
            CreateWindowExW(0, crate::wide("BUTTON").as_ptr(), crate::wide(label).as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP, x, hh - 48, 88, 34, h, id as HMENU, GetModuleHandleW(null()), null());
        }
        SendMessageW(edit, 0x00B1, 0, -1); // EM_SETSEL: all selected, typing replaces
        SetFocus(edit);
        return 0;
    }
    let Some(st) = (GetWindowLongPtrW(h, GWLP_USERDATA) as *mut EditState).as_mut() else { return 0 };
    match msg {
        WM_CLOSE => { EndDialog(h, IDCANCEL as isize); }
        WM_COMMAND if wp >> 16 == 0 => {
            if wp as i32 == IDOK {
                let edit = GetDlgItem(h, EDIT_ID);
                let mut buf = vec![0u16; 8192];
                let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
                st.out = Some(String::from_utf16_lossy(&buf[..n]).replace("\r\n", "\n"));
            }
            EndDialog(h, wp as isize);
        }
        _ => return 0,
    }
    1
}

/// Asks for a line (or a note) and waits; None on cancel. The bar's thread owns the modal loop.
fn edit_text(title: &str, initial: &str, multi: bool) -> Option<String> {
    let mut st = EditState { title: title.to_string(), initial: initial.to_string(), multi, out: None };
    let template = [WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN, WS_EX_TOPMOST | WS_EX_TOOLWINDOW, 0, 0, 0, 0];
    let owner = crate::BAR.load(Relaxed) as HWND;
    unsafe {
        DialogBoxIndirectParamW(GetModuleHandleW(null()), template.as_ptr().cast(), owner,
            Some(edit_proc), &mut st as *mut EditState as isize);
    }
    st.out
}

#[cfg(test)]
mod tests {
    use super::{capsule_text, parse_todos, render_todos, truncate, Todo};

    #[test]
    fn todos_parse_tick_and_round_trip() {
        let items = parse_todos("# hint\nbuy milk\n[x] done thing\n✓ also done\ndone: third\n[ ] open box\n\n");
        assert_eq!(items, vec![
            Todo { done: false, text: "buy milk".into() },
            Todo { done: true, text: "done thing".into() },
            Todo { done: true, text: "also done".into() },
            Todo { done: true, text: "third".into() },
            Todo { done: false, text: "open box".into() },
        ]);
        assert_eq!(parse_todos(&render_todos(&items)), items); // saving never loses a tick
        assert_eq!(render_todos(&[]), "");
    }

    #[test]
    fn capsule_and_note_texts_stay_short() {
        assert_eq!(capsule_text("☑ 2", "☀ 26°", true), "⧉ ☑ 2 · ☀ 26° · ♪");
        assert_eq!(capsule_text("☑ 0", "", false), "⧉ ☑ 0");
        assert_eq!(truncate("abcdefghij", 4), "abcd…");
        assert_eq!(truncate("短", 4), "短");
    }
}
