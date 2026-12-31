//! "Jump to the agent that needs me": bring its terminal to the front.
//!
//! Honest limits: a Claude Code hook event carries the session id and the working directory, never a window or a
//! process id, and there is no protocol to ask it where it runs. So this looks for a window that plausibly hosts
//! the session — a terminal (or an editor with an integrated terminal) whose title names the project or Claude —
//! and only jumps when one window clearly wins. With several plain terminals and nothing to tell them apart it
//! refuses (`false`) rather than raising the wrong one and calling it done.
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, IsWindowVisible},
};

/// Programs that host a terminal session directly.
const TERMINALS: [&str; 10] = [
    "windowsterminal.exe", "conhost.exe", "openconsole.exe", "cmd.exe", "powershell.exe",
    "pwsh.exe", "alacritty.exe", "wezterm-gui.exe", "mintty.exe", "tabby.exe",
];
/// Editors whose integrated terminal is a common home for Claude Code.
const EDITORS: [&str; 7] = ["code.exe", "cursor.exe", "windsurf.exe", "idea64.exe", "pycharm64.exe", "webstorm64.exe", "claude.exe"];

/// How plausibly this window hosts the session in `project`; 0 = no reason to think so.
fn score(exe: &str, title: &str, project: &str) -> u32 {
    let name = exe.rsplit(['\\', '/']).next().unwrap_or(exe).to_ascii_lowercase();
    let title = title.to_lowercase();
    // only a plausible host counts: a browser tab titled with the project is not where the session runs
    let mut s = if TERMINALS.contains(&name.as_str()) {
        2
    } else if EDITORS.contains(&name.as_str()) {
        1
    } else {
        return 0;
    };
    if !project.is_empty() && title.contains(&project.to_lowercase()) {
        s += 4;
    }
    if title.contains("claude") {
        s += 3;
    }
    s
}

/// The winning score's index, when one window clearly hosts the session: a host whose title names the project or
/// Claude, or the only terminal there is. Ties go to the first in z-order, the most recently used. Several
/// undistinguished terminals are a refusal, not a guess.
fn pick(scores: &[u32]) -> Option<usize> {
    let (best, &top) = scores.iter().enumerate().max_by_key(|&(i, &s)| (s, std::cmp::Reverse(i)))?;
    if top >= 3 {
        return Some(best);
    }
    let hosts: Vec<usize> = scores.iter().enumerate().filter(|&(_, &s)| s >= 2).map(|(i, _)| i).collect();
    match hosts[..] { [only] => Some(only), _ => None }
}

struct Found {
    project: String,
    wins: Vec<(HWND, u32)>,
}

unsafe extern "system" fn collect(h: HWND, lp: LPARAM) -> i32 {
    let f = &mut *(lp as *mut Found);
    if IsWindowVisible(h) == 0 {
        return 1;
    }
    let mut buf = [0u16; 256];
    let n = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
    let title = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
    if title.is_empty() {
        return 1;
    }
    let s = score(&crate::apps::exe_of(h), &title, &f.project);
    if s > 0 {
        f.wins.push((h, s));
    }
    1
}

/// Raises the window that hosts the session in `project`; false when none can be told apart (the caller says so).
pub(crate) fn to_terminal(project: &str) -> bool {
    let mut f = Found { project: project.to_string(), wins: Vec::new() };
    unsafe { EnumWindows(Some(collect), &mut f as *mut _ as LPARAM) };
    let scores: Vec<u32> = f.wins.iter().map(|w| w.1).collect();
    match pick(&scores) {
        Some(i) => {
            winrust_common::fg::force_restore_async(f.wins[i].0);
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_named_terminal_wins() {
        assert_eq!(score(r"C:\x\WindowsTerminal.exe", "winrust-fork — Claude Code", "winrust-fork"), 9);
        assert_eq!(score(r"C:\x\code.exe", "mod.rs — winrust-fork", "winrust-fork"), 5);
        assert_eq!(score(r"C:\x\chrome.exe", "winrust-fork at GitHub — Claude", "winrust-fork"), 0, "not a host");
        assert_eq!(score(r"C:\x\notepad.exe", "notes", "winrust-fork"), 0);
        assert_eq!(pick(&[2, 9, 2]), Some(1));
        assert_eq!(pick(&[4, 4]), Some(0), "a tie goes to the front-most");
    }

    #[test]
    fn undistinguished_terminals_are_refused() {
        assert_eq!(pick(&[2, 2]), None, "two plain terminals: no guess");
        assert_eq!(pick(&[2]), Some(0), "the only terminal is clear enough");
        assert_eq!(pick(&[1, 1]), None, "editors alone say nothing");
        assert_eq!(pick(&[]), None);
        assert_eq!(pick(&[0, 4]), Some(1), "a host title naming Claude is enough");
    }
}
