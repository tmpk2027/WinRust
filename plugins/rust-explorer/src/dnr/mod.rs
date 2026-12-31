//! DNR dual-panel mode (DOS Navigator style, own implementation): the left panel is the full
//! WinRust file list, the right panel is an orthodox second panel. F5/F6 copy/move between
//! panels, Insert marks, Tab switches, Ctrl+U swaps, Ctrl+= equalises, Alt+F1/F2 pick a drive,
//! Ctrl+Q quick view, a command line and an F-key bar sit at the bottom. View menu turns it off.
//! The panels are the optional "dnr" plugin: without that component installed the explorer
//! stays single-pane, and removing the plugin drops an open window back to one pane.
#![allow(unsafe_op_in_unsafe_fn)]
use crate::*;
use std::collections::BTreeSet;

pub(crate) mod cmd;
pub(crate) mod ops;
mod panel;
pub(crate) mod prompt;
pub(crate) mod view;
pub(crate) use panel::{bar_proc, panel_proc};
pub(crate) use prompt::ask;
pub(crate) use view::show as view_file;

#[derive(Clone)]
pub(crate) struct Entry { pub name: String, pub dir: bool, pub size: u64, pub time: u64 }

pub(crate) struct Dnr {
    pub on: bool, pub quick: bool, pub right_active: bool,
    pub dir: PathBuf, pub rows: Vec<Entry>, pub cursor: usize, pub top: usize,
    pub marked: BTreeSet<String>, pub panel: HWND, pub bar: HWND, pub cmd: HWND,
    pub split: f32, pub err: Option<String>, pub sort: u8, pub stamp: Option<std::time::SystemTime>,
    pub seen_sel: Vec<PathBuf>, pub history: Vec<String>, pub hist_pos: usize,
}
thread_local! {
    pub(crate) static D: RefCell<Dnr> = const { RefCell::new(Dnr {
        on: true, quick: false, right_active: false, dir: PathBuf::new(), rows: vec![], cursor: 0, top: 0,
        marked: BTreeSet::new(), panel: 0 as _, bar: 0 as _, cmd: 0 as _, split: 0.5, err: None, sort: 0,
        stamp: None, seen_sel: vec![], history: vec![], hist_pos: 0,
    }) };
}
pub(crate) const BAR_H: i32 = 30;

fn state_file() -> PathBuf {
    PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join(r"rust-explorer\dnr.txt")
}
fn home() -> PathBuf {
    env::var_os("USERPROFILE").map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(|| PathBuf::from(r"C:\"))
}
/// The dnr plugin component is the key: no component, no second pane.
pub(crate) fn installed() -> bool {
    winrust_common::install::component_path(r"dnr\dnr.exe").is_file()
}
pub(crate) fn on() -> bool { !desk() && installed() && D.with_borrow(|d| d.on) }
pub(crate) fn quick() -> bool { D.with_borrow(|d| d.quick) }
pub(crate) fn right_active() -> bool { D.with_borrow(|d| d.right_active) }
pub(crate) fn right_dir() -> PathBuf { D.with_borrow(|d| d.dir.clone()) }
pub(crate) fn label() -> String {
    let base = t!("Две панели (DNR)", "Dual panels (DNR)", ja: "2ペイン (DNR)", pt: "Dois painéis (DNR)", zh: "双栏面板（DNR）", es: "Dos paneles (DNR)", de: "Zwei Panels (DNR)", fr: "Deux panneaux (DNR)", tr: "Çift panel (DNR)", tw: "雙欄面板（DNR）", ko: "이중 패널 (DNR)", uk: "Дві панелі (DNR)");
    if installed() { base.to_string() } else {
        format!("{base} {}", t!("(плагин не установлен)", "(plugin not installed)", ja: "(プラグイン未インストール)", pt: "(plugin não instalado)", zh: "（插件未安装）", es: "(plugin no instalado)", de: "(Plugin nicht installiert)", fr: "(plugin non installé)", tr: "(eklenti kurulu değil)", tw: "（插件未安裝）", ko: "(플러그인 미설치)", uk: "(плагін не встановлено)"))
    }
}

pub(crate) fn save() {
    let text = D.with_borrow(|d| format!("on={}\nquick={}\nsplit={:.3}\nright={}\n", d.on as u8, d.quick as u8, d.split, d.dir.display()));
    let f = state_file();
    if let Some(p) = f.parent() { let _ = fs::create_dir_all(p); }
    let _ = fs::write(f, text);
}
fn load_state() {
    let Ok(text) = fs::read_to_string(state_file()) else { return }; // first run: DNR on, as asked
    D.with_borrow_mut(|d| {
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("on=") { d.on = v.trim() != "0"; }
            if let Some(v) = line.strip_prefix("quick=") { d.quick = v.trim() == "1"; }
            if let Some(v) = line.strip_prefix("split=") { if let Ok(x) = v.trim().parse::<f32>() { d.split = x.clamp(0.25, 0.75); } }
            if let Some(v) = line.strip_prefix("right=") { let p = PathBuf::from(v.trim()); if p.is_dir() { d.dir = p; } }
        }
    });
}

/// Creates the right panel, the F-key bar and the command line inside the folder window.
pub(crate) unsafe fn init(parent: HWND) {
    load_state();
    // dnr.exe launches us with --dnr [--dnr-right=<folder>]: panels on, right folder set.
    for a in env::args().skip(1) {
        if a == "--dnr" && installed() { D.with_borrow_mut(|d| d.on = true); }
        if let Some(p) = a.strip_prefix("--dnr-right=") {
            let p = PathBuf::from(p);
            if p.is_dir() { D.with_borrow_mut(|d| d.dir = p); }
        }
    }
    if right_dir().as_os_str().is_empty() { D.with_borrow_mut(|d| d.dir = home()); }
    let inst = GetModuleHandleW(ptr::null());
    let panel = CreateWindowExW(0, w("RxDnr").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | WS_TABSTOP, 0, 0, 0, 0, parent, 0 as _, inst, ptr::null());
    let bar = CreateWindowExW(0, w("RxDnrBar").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE, 0, 0, 0, 0, parent, 0 as _, inst, ptr::null());
    let cmd = CreateWindowExW(0, w("EDIT").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32, 0, 0, 0, 0, bar, 0 as _, inst, ptr::null());
    panel::subclass_cmd(cmd);
    D.with_borrow_mut(|d| { d.panel = panel; d.bar = bar; d.cmd = cmd; });
    refresh();
    SetTimer(panel, 1, 700, None); // right folder changes + quick-view selection follow
}

/// View menu: dual panels on/off, remembered. Turning off restores nav pane + details exactly.
pub(crate) unsafe fn toggle(h: HWND) {
    if !installed() {
        let text = t!("Две панели (DNR) — необязательный плагин. Установите «双栏文件管理器（DNR）» в установщике WinRust, и вторая панель появится здесь; без плагина проводник работает как обычно.", "Dual panels (DNR) is an optional plugin. Install 'Dual panels (DNR)' in the WinRust installer and the second pane appears here; without the plugin the explorer works as usual.", ja: "2ペイン (DNR) は任意プラグインです。WinRust インストーラーで「2ペイン (DNR)」を入れると第2ペインが現れます。なしでは通常どおりです。", pt: "Painéis duplos (DNR) é um plugin opcional. Instale 'Painéis duplos (DNR)' no instalador do WinRust e o segundo painel aparece aqui; sem o plugin o explorador funciona como sempre.", zh: "双栏面板（DNR）是可选插件。在 WinRust 安装器里装上「双栏文件管理器（DNR）」，第二栏就会出现在这里；没装插件时资源管理器照常单栏。", es: "Dos paneles (DNR) es un plugin opcional. Instala «Dos paneles (DNR)» en el instalador de WinRust y el segundo panel aparecerá aquí; sin el plugin el explorador funciona como siempre.", de: "Zwei Panels (DNR) ist ein optionales Plugin. Installiere „Zwei Panels (DNR)“ im WinRust-Installer, dann erscheint das zweite Panel hier; ohne Plugin läuft der Explorer wie üblich.", fr: "Deux panneaux (DNR) est un plugin optionnel. Installez « Deux panneaux (DNR) » dans l'installateur WinRust et le second panneau apparaîtra ici ; sans le plugin, l'explorateur fonctionne comme d'habitude.", tr: "Çift panel (DNR) isteğe bağlı bir eklentidir. WinRust yükleyicisinde 'Çift panel (DNR)'i kurun, ikinci panel burada belirsin; eklenti olmadan gezgin her zamanki gibi çalışır.", tw: "雙欄面板（DNR）是可選插件。在 WinRust 安裝器裡裝上「雙欄檔案管理員（DNR）」，第二欄就會出現在這裡；沒裝插件時檔案總管照常單欄。", ko: "이중 패널(DNR)은 선택 플러그인입니다. WinRust 설치 프로그램에서 '이중 패널(DNR)'을 설치하면 두 번째 패널이 여기에 나타납니다. 플러그인이 없으면 탐색기는 평소처럼 동작합니다.", uk: "Дві панелі (DNR) — необов'язковий плагін. Встановіть «Дві панелі (DNR)» в інсталяторі WinRust, і друга панель з'явиться тут; без плагіна провідник працює як зазвичай.");
        MessageBoxW(h, w(text).as_ptr(), w(label().as_str()).as_ptr(), MB_OK | MB_ICONINFORMATION);
        return;
    }
    D.with_borrow_mut(|d| { d.on = !d.on; if !d.on { d.right_active = false; } });
    save();
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(h, &mut cr);
    ui::layout_children(cr.right, cr.bottom);
    InvalidateRect(h, ptr::null(), 0);
    if on() { refresh(); }
}

/// Width of the left list in DNR mode: `split` of the space after the left margin, splitter excluded.
pub(crate) fn left_w(cw: i32) -> i32 {
    let avail = (cw - ui::sc(ui::LIST_MARGIN) - ui::sc(6)).max(0);
    ((avail as f32 * D.with_borrow(|d| d.split)) as i32).clamp(ui::sc(220).min(avail), (avail - ui::sc(220)).max(ui::sc(220).min(avail)))
}
/// Bottom reserve for the F-key bar + command line (0 in single-panel mode).
pub(crate) fn bottom_h() -> i32 { if on() { ui::sc(BAR_H) } else { 0 } }

/// Places/hides the DNR children for a client area of cw x ch. Called from the layout.
pub(crate) unsafe fn place(cw: i32, ch: i32) {
    let (panel, bar, cmd, is_on) = D.with_borrow(|d| (d.panel, d.bar, d.cmd, d.on && installed()));
    if panel.is_null() { return; }
    let show = if is_on && !desk() { SW_SHOW } else { SW_HIDE };
    for x in [panel, bar, cmd] { ShowWindow(x, show); }
    if show == SW_HIDE { return; }
    let top = ui::sc(ui::CHROME_H);
    let h = (ch - top - ui::sc(ui::STATUS_H) - bottom_h()).max(0);
    let x = ui::sc(ui::LIST_MARGIN) + left_w(cw) + ui::sc(6);
    MoveWindow(panel, x, top, (cw - x).max(0), h, 1);
    let by = ch - ui::sc(ui::STATUS_H) - bottom_h();
    MoveWindow(bar, 0, by, cw, bottom_h(), 1);
    // command line on the right half of the bar; the F keys take the left
    let cmd_x = (cw as f32 * 0.58) as i32;
    MoveWindow(cmd, cmd_x + ui::sc(8), ui::sc(4), (cw - cmd_x - ui::sc(16)).max(0), ui::sc(22), 1);
    InvalidateRect(bar, ptr::null(), 0);
}

pub(crate) fn sort_rows(rows: &mut [Entry], sort: u8) {
    let ext = |n: &str| n.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    rows.sort_by(|a, b| {
        if a.name == ".." { return std::cmp::Ordering::Less; }
        if b.name == ".." { return std::cmp::Ordering::Greater; }
        b.dir.cmp(&a.dir).then_with(|| match sort {
            1 => ext(&a.name).cmp(&ext(&b.name)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            2 => b.time.cmp(&a.time),
            3 => b.size.cmp(&a.size),
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        })
    });
}

/// Reads the right folder again (hidden files follow the left panel's Ctrl+H choice).
pub(crate) fn refresh() {
    let (dir, sort, keep) = D.with_borrow(|d| (d.dir.clone(), d.sort, d.rows.get(d.cursor).map(|r| r.name.clone())));
    let (mut rows, mut err) = (Vec::new(), None);
    if dir.parent().is_some() { rows.push(Entry { name: "..".into(), dir: true, size: 0, time: 0 }); }
    match fs::read_dir(&dir) {
        Ok(rd) => {
            let (show_h, show_s) = (SHOW_HIDDEN.load(Relaxed), SHOW_SYSTEM.load(Relaxed));
            for e in rd.flatten() {
                let Ok(m) = e.metadata() else { continue };
                if concealed(m.file_attributes(), show_h, show_s) { continue; }
                rows.push(Entry { name: e.file_name().to_string_lossy().into_owned(), dir: m.is_dir(), size: if m.is_dir() { 0 } else { m.len() }, time: m.last_write_time() });
            }
        }
        Err(e) => err = Some(e.to_string()),
    }
    sort_rows(&mut rows, sort);
    D.with_borrow_mut(|d| {
        d.rows = rows; d.err = err;
        d.stamp = fs::metadata(&dir).and_then(|m| m.modified()).ok();
        d.marked.retain(|n| d.rows.iter().any(|r| &r.name == n));
        d.cursor = keep.and_then(|n| d.rows.iter().position(|r| r.name == n)).unwrap_or_else(|| d.cursor.min(d.rows.len().saturating_sub(1)));
        d.top = d.top.min(d.cursor);
    });
    repaint();
}
pub(crate) fn repaint() {
    let (panel, bar, cmd) = D.with_borrow(|d| (d.panel, d.bar, d.cmd));
    unsafe {
        if !panel.is_null() { InvalidateRect(panel, ptr::null(), 0); }
        if !bar.is_null() { InvalidateRect(bar, ptr::null(), 0); }
        if !cmd.is_null() {
            let dir = if right_active() { right_dir() } else { cur_dir() };
            SendMessageW(cmd, 0x1501, 1, w(&format!("{}>", dir.display())).as_ptr() as isize); // EM_SETCUEBANNER
        }
    }
}
pub(crate) fn set_right(dir: PathBuf) {
    if !dir.is_dir() { return; }
    D.with_borrow_mut(|d| { d.dir = dir; d.cursor = 0; d.top = 0; d.marked.clear(); });
    save();
    refresh();
}
pub(crate) fn focus_right() {
    D.with_borrow_mut(|d| d.right_active = true);
    let panel = D.with_borrow(|d| d.panel);
    unsafe { if !panel.is_null() { SetFocus(panel); } }
    repaint();
}
pub(crate) fn focus_left() {
    D.with_borrow_mut(|d| d.right_active = false);
    let list = ST.with_borrow(|st| st.list);
    unsafe { if !list.is_null() { SetFocus(list); } }
    repaint();
}
/// Marked paths of the right panel, or the cursor row when nothing is marked (".." never counts).
pub(crate) fn right_paths() -> Vec<PathBuf> {
    D.with_borrow(|d| {
        if !d.marked.is_empty() {
            return d.rows.iter().filter(|r| d.marked.contains(&r.name)).map(|r| d.dir.join(&r.name)).collect();
        }
        d.rows.get(d.cursor).filter(|r| r.name != "..").map(|r| vec![d.dir.join(&r.name)]).unwrap_or_default()
    })
}
pub(crate) fn cursor_path() -> Option<PathBuf> {
    D.with_borrow(|d| d.rows.get(d.cursor).filter(|r| r.name != "..").map(|r| d.dir.join(&r.name)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn e(name: &str, dir: bool, size: u64, time: u64) -> Entry { Entry { name: name.into(), dir, size, time } }
    #[test]
    fn parent_first_folders_first_then_sort() {
        let mut rows = vec![e("b.txt", false, 5, 2), e("..", true, 0, 0), e("A", true, 0, 0), e("a.zip", false, 9, 1)];
        sort_rows(&mut rows, 0);
        assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["..", "A", "a.zip", "b.txt"]);
        sort_rows(&mut rows, 3);
        assert_eq!(rows[2].name, "a.zip"); // biggest file first among files
        sort_rows(&mut rows, 2);
        assert_eq!(rows[2].name, "b.txt"); // newest first
        sort_rows(&mut rows, 1);
        assert_eq!(rows[2].name, "b.txt"); // .txt before .zip
    }
}
