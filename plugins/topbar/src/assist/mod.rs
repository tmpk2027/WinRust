//! Tools3000-style helpers on the bar: OCR / translate / action-flow keys (wintools), text
//! expansion, keyboard remapping, and the file-dialog folder jump. The two typing features are
//! off by default and isolated: a broken rule file disables only itself, the hook reads a cached
//! table with `try_read` (never the filesystem, never blocking), and every synthetic key is sent
//! by a worker thread — `SendInput` inside `WH_KEYBOARD_LL` deadlocks upstream hooks (#1069).

use super::*;
use std::sync::{Arc, RwLock};

mod act;
mod dialog;
mod rules;

pub(crate) use act::{on_action, open_rule_file, rule_counts};
pub(crate) const MSG: u32 = WM_APP + 92; // posted by the keyboard hook: wp = an ACT_* below
pub(crate) const ACT_OCR: usize = 0; pub(crate) const ACT_TRANSLATE: usize = 1; pub(crate) const ACT_FLOW: usize = 2;
pub(crate) const ACT_DIALOG: usize = 3; pub(crate) const ACT_EXPAND: usize = 4; pub(crate) const ACT_REMAP: usize = 5;
const TAG: usize = 0x5752_4153; // dwExtraInfo of our injected keys ("WRAS"): the hook skips them

#[derive(Default)]
struct Cache {
    expand: Arc<rules::ExpandRules>,
    remap: Arc<rules::RemapRules>,
    stamps: [Option<std::time::SystemTime>; 2],
}

static CACHE: std::sync::OnceLock<RwLock<Cache>> = std::sync::OnceLock::new();
fn cache() -> &'static RwLock<Cache> { CACHE.get_or_init(|| RwLock::new(Cache::default())) }

/// `%APPDATA%\WinRust\<name>` — beside `shortcuts.txt`, not with the bar's own option files.
pub(super) fn rule_file(name: &str) -> Option<PathBuf> {
    std::env::var_os("APPDATA").filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("WinRust").join(name))
}

fn stamp(name: &str) -> Option<std::time::SystemTime> {
    rule_file(name).and_then(|f| std::fs::metadata(f).ok()).and_then(|m| m.modified().ok())
}

/// UI thread only: start the injection worker and (re)load whichever rule file changed on disk.
/// Called at startup, on the bar's slow tick, and from the settings rows, so editing a rule file
/// takes effect without restarting the bar. A missing or unreadable file is simply no rules.
pub(crate) fn sync() { sync_inner(false); }
pub(crate) fn force_sync() { sync_inner(true); }
fn sync_inner(force: bool) {
    init_worker();
    let _ = (opt(Opt::TextExpand), opt(Opt::KeyRemap)); // warm the option cache off the hook thread
    let stamps = [stamp("expand.txt"), stamp("remap.txt")];
    let Ok(mut c) = cache().write() else { return };
    if force || c.stamps[0] != stamps[0] {
        let text = rule_file("expand.txt").and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        c.expand = Arc::new(rules::parse_expand(&text));
    }
    if force || c.stamps[1] != stamps[1] {
        let text = rule_file("remap.txt").and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        c.remap = Arc::new(rules::parse_remap(&text));
    }
    c.stamps = stamps;
}

enum Job {
    Expand { backs: usize, text: String, trigger: char },
    Key { mods: Vec<u16>, vk: Option<u16>, down: bool, repeat: bool },
}

static WORKER: std::sync::OnceLock<Option<std::sync::mpsc::SyncSender<Job>>> = std::sync::OnceLock::new();
fn init_worker() {
    WORKER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::sync_channel::<Job>(64);
        std::thread::Builder::new().name("assist-keys".into()).spawn(move || {
            for job in rx {
                unsafe { run_job(job) };
            }
        }).ok().map(|_| tx)
    });
}
fn queue(job: Job) -> bool { WORKER.get().and_then(Option::as_ref).is_some_and(|tx| tx.try_send(job).is_ok()) }

fn extended(vk: u16) -> u32 {
    if matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x6F | 0x90 | 0xA3 | 0xA5) { KEYEVENTF_EXTENDEDKEY } else { 0 }
}

unsafe fn run_job(job: Job) {
    let mut v: Vec<INPUT> = Vec::new();
    match job {
        Job::Expand { backs, text, trigger } => {
            let mut st: SYSTEMTIME = zeroed();
            GetLocalTime(&mut st);
            let text = text
                .replace("{date}", &format!("{:04}-{:02}-{:02}", st.wYear, st.wMonth, st.wDay))
                .replace("{time}", &format!("{:02}:{:02}", st.wHour, st.wMinute));
            for _ in 0..backs {
                v.push(key_input(VK_BACK, 0, TAG));
                v.push(key_input(VK_BACK, KEYEVENTF_KEYUP, TAG));
            }
            for unit in text.encode_utf16().chain(trigger.to_string().encode_utf16()) {
                for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
                    let mut i: INPUT = zeroed();
                    i.r#type = INPUT_KEYBOARD;
                    i.Anonymous.ki.wScan = unit;
                    i.Anonymous.ki.dwFlags = flags;
                    i.Anonymous.ki.dwExtraInfo = TAG;
                    v.push(i);
                }
            }
        }
        Job::Key { mods, vk, down, repeat } => {
            if down && !repeat {
                v.extend(mods.iter().map(|&m| key_input(m, extended(m), TAG)));
            }
            if let Some(vk) = vk {
                v.push(key_input(vk, extended(vk) | if down { 0 } else { KEYEVENTF_KEYUP }, TAG));
            }
            if !down {
                v.extend(mods.iter().rev().map(|&m| key_input(m, extended(m) | KEYEVENTF_KEYUP, TAG)));
            }
        }
    }
    if !v.is_empty() {
        SendInput(v.len() as u32, v.as_ptr(), size_of::<INPUT>() as i32);
    }
}

thread_local! {
    static HELD_REMAP: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) }; // remapped keys currently down (hook thread)
    static BUF: RefCell<Buf> = const { RefCell::new(Buf::new()) };
}

#[derive(Clone)]
struct Buf {
    text: String,
    last_ms: u32,
    fg: isize,
    dead: bool, // the word outgrew the buffer: no match until the next boundary
}
impl Buf {
    const fn new() -> Self { Buf { text: String::new(), last_ms: 0, fg: 0, dead: false } }
    fn clear(&mut self) { self.text.clear(); self.dead = false; }
}
fn clear_buf() { BUF.with_borrow_mut(|b| b.clear()); }

/// True when this key is remapped (the lock/volume OSDs in the hook ask, so CapsLock=Esc does
/// not flash "Caps Lock" on its way to becoming Esc).
pub(crate) fn remapped(vk: u32) -> bool {
    opt(Opt::KeyRemap) != 0 && cache().try_read().is_ok_and(|c| c.remap.get(vk).is_some())
}

/// Before the configurable shortcuts: key remapping, plus forgetting a half-typed abbreviation
/// when a chord or navigation key intervenes (the shortcut may swallow that key, so the
/// expansion pass below would never see it). True = swallow the key.
pub(crate) unsafe fn pre_shortcut(k: &KBDLLHOOKSTRUCT, down: bool) -> bool {
    if k.dwExtraInfo == TAG {
        return true; // our own injection; the hook's injected check normally catches it first
    }
    if opt(Opt::KeyRemap) != 0 {
        if let Some(rule) = cache().try_read().ok().and_then(|c| c.remap.get(k.vkCode)) {
            clear_buf();
            let held = HELD_REMAP.with_borrow(|h| h.contains(&k.vkCode));
            let job = |down: bool, repeat: bool| Job::Key {
                mods: rules::mod_vks(rule.mods),
                vk: rule.vk.map(|v| v as u16),
                down,
                repeat,
            };
            return match (down, held) {
                (true, false) if queue(job(true, false)) => {
                    HELD_REMAP.with_borrow_mut(|h| h.push(k.vkCode));
                    true
                }
                (true, true) => {
                    queue(job(true, true)); // auto-repeat of the target key only
                    true
                }
                (false, true) => {
                    HELD_REMAP.with_borrow_mut(|h| h.retain(|&v| v != k.vkCode));
                    queue(job(false, false)); // even if the queue is full the original up must not leak
                    true
                }
                _ => false, // key-up of a press we never took, or a full queue: the key stays itself
            };
        }
    }
    if down && matches!(k.vkCode as u16, VK_LWIN | VK_RWIN | VK_LCONTROL | VK_RCONTROL | VK_LMENU | VK_RMENU | VK_ESCAPE | VK_TAB | VK_RETURN | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_DELETE | 0x70..=0x87) {
        clear_buf();
    }
    false
}

/// After the configurable shortcuts: text expansion. Only plain typing is watched — any Ctrl /
/// Alt / Win chord, navigation key, IME composition key, password field, our own windows, a
/// foreground change, or a five-second pause forgets the buffer. True = the trigger key was
/// swallowed and the expansion is queued (a full queue leaves the typed text untouched).
pub(crate) unsafe fn expand_key(k: &KBDLLHOOKSTRUCT, down: bool) -> bool {
    if !down || opt(Opt::TextExpand) == 0 {
        if opt(Opt::TextExpand) == 0 {
            clear_buf();
        }
        return false;
    }
    let held = |vk: u16| GetAsyncKeyState(vk as i32) < 0;
    let altgr = held(VK_RMENU) && held(VK_CONTROL) && !held(VK_LMENU) && !held(VK_LCONTROL);
    if held(VK_LWIN) || held(VK_RWIN) || (!altgr && (held(VK_CONTROL) || held(VK_MENU))) {
        clear_buf();
        return false;
    }
    match k.vkCode as u16 {
        VK_BACK => {
            BUF.with_borrow_mut(|b| {
                b.text.pop();
            });
            return false;
        }
        VK_ESCAPE | VK_TAB | VK_RETURN | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_DELETE | 0xE5 | 0x70..=0x87 => {
            clear_buf();
            return false;
        }
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_CAPITAL => return false,
        _ => {}
    }
    let fg = GetForegroundWindow();
    let mut pid = 0;
    GetWindowThreadProcessId(fg, &mut pid);
    if fg.is_null() || pid == std::process::id() || focus_is_password(fg) {
        clear_buf();
        return false;
    }
    let Some(c) = typed_char(k, held(VK_SHIFT), altgr, fg) else { return false };
    BUF.with_borrow_mut(|b| {
        if b.fg != fg as isize || k.time.wrapping_sub(b.last_ms) > rules::BUFFER_TIMEOUT_MS {
            b.clear();
        }
        b.fg = fg as isize;
        b.last_ms = k.time;
        if rules::is_trigger(c) {
            let hit = (!b.dead).then(|| cache().try_read().ok().and_then(|c| rules::match_expand(&c.expand, &b.text))).flatten();
            if let Some((backs, text)) = hit {
                b.clear();
                return queue(Job::Expand { backs, text, trigger: c });
            }
            if c == ' ' {
                b.clear(); // a word that matched nothing is forgotten at its boundary
            } else if b.text.chars().count() < rules::MAX_ABBREV {
                b.text.push(c); // punctuation inside a word (`e.g`, `;sig`) can still grow into an abbreviation
            }
            false
        } else if b.dead {
            false
        } else if b.text.chars().count() >= rules::MAX_ABBREV {
            b.clear();
            b.dead = true;
            false
        } else {
            b.text.push(c);
            false
        }
    })
}

/// The character this key types in the foreground window's layout, dead keys excluded (the
/// no-state-change flag keeps a pending dead key for the real keystroke that follows).
unsafe fn typed_char(k: &KBDLLHOOKSTRUCT, shift: bool, altgr: bool, fg: HWND) -> Option<char> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, GetKeyboardLayout, ToUnicodeEx};
    let mut ks = [0u8; 256];
    if shift {
        ks[VK_SHIFT as usize] = 0x80;
    }
    if altgr {
        ks[VK_CONTROL as usize] = 0x80;
        ks[VK_MENU as usize] = 0x80;
        ks[VK_RMENU as usize] = 0x80;
    }
    if GetKeyState(VK_CAPITAL as i32) & 1 != 0 {
        ks[VK_CAPITAL as usize] = 0x01;
    }
    let tid = GetWindowThreadProcessId(fg, null_mut());
    let mut buf = [0u16; 8];
    let n = ToUnicodeEx(k.vkCode, k.scanCode, ks.as_ptr(), buf.as_mut_ptr(), buf.len() as i32, 0x4, GetKeyboardLayout(tid));
    if n <= 0 {
        return None;
    }
    char::decode_utf16(buf[..n as usize].iter().copied()).filter_map(Result::ok).find(|c| *c >= ' ' && *c != '\u{7f}')
}

/// A password field must never be watched or expanded into. Best effort: the standard Edit
/// control's ES_PASSWORD style and password-named classes (some toolkits); a custom-drawn field
/// that hides both cannot be told apart from ordinary text. The secure desktop (Win+L, UAC)
/// never reaches this hook at all.
unsafe fn focus_is_password(fg: HWND) -> bool {
    let tid = GetWindowThreadProcessId(fg, null_mut());
    let mut gui: GUITHREADINFO = zeroed();
    gui.cbSize = size_of::<GUITHREADINFO>() as u32;
    if tid == 0 || GetGUIThreadInfo(tid, &mut gui) == 0 || gui.hwndFocus.is_null() {
        return false;
    }
    let mut cls = [0u16; 64];
    let n = GetClassNameW(gui.hwndFocus, cls.as_mut_ptr(), 64).max(0) as usize;
    let class = String::from_utf16_lossy(&cls[..n]).to_ascii_lowercase();
    class.contains("password") || (class == "edit" && GetWindowLongW(gui.hwndFocus, GWL_STYLE) as u32 & 0x20 != 0)
}
