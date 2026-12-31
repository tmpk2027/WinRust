//! Claude Code in the island: its hooks run `topbar --hook`, which hands the event to the running bar through a named
//! pipe. The bar shows what the session does, and a card for a permission request; the answer goes back the same way.
//! No answer (no bar, a full screen game, "In terminal", a timeout) leaves the question to Claude Code's own dialog,
//! which is on screen all along: the first of the two to be answered wins.
//!
//! The bubble is one session at a time (the latest event wins, as before) in one of four phases: working (a spinner),
//! waiting for the user (an amber dot, and past a minute the wait itself with an amber glow), done (a green dot for a
//! few seconds) and failed (a red dot). The hooks carry no window or process id, so "jump to the agent" can only look
//! for a terminal/editor window that plausibly hosts the session (`jump.rs`); when none is clear it says so instead
//! of pretending the protocol told us where the session lives.
pub(crate) mod event;
pub(crate) mod hooks;
pub(crate) mod jump;
pub(crate) mod pipe;

use std::sync::{Mutex, atomic::AtomicBool, mpsc::Sender};

/// A permission request waiting for a click.
pub(crate) struct Card {
    pub id: u64,
    pub ask: event::Event,
    /// Tick the request arrived: past a minute the card says how long it has waited.
    pub since: u64,
    /// Tick it appeared on screen (0: not drawn yet). "Allow" works only a moment later.
    pub shown: u64,
    /// The whole call is on the card: without that there is no "Allow".
    pub fits: bool,
    pub reply: Sender<&'static str>,
}

/// What the bubble says the session is doing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Phase {
    Working,
    /// Blocked on the user: a permission the card cannot take (a question, a plan, a second request), so the
    /// terminal is where it waits.
    Waiting,
    Done,
    /// The last tool call failed; the session usually carries on, so this is news for a few seconds, not a state.
    Failed,
}

impl Phase {
    /// The user is the one being waited on, or there is a result to look at: the bubble takes clicks.
    pub(crate) fn needs_me(self) -> bool {
        self != Phase::Working
    }
    /// How long the phase stays up with no newer event.
    fn life_ms(self) -> u64 {
        match self {
            Phase::Working | Phase::Waiting => STALE_MS,
            Phase::Done => 6_000,
            Phase::Failed => 8_000,
        }
    }
}

/// The status bubble: one session, its phase, and when that phase began.
#[derive(Clone, Debug)]
pub(crate) struct Bubble {
    pub line: String,
    pub project: String,
    pub session: String,
    pub phase: Phase,
    /// Tick the phase began (for Waiting: when the user started being waited on).
    pub since: u64,
    /// Tick of the latest event of this session.
    pub updated: u64,
}

impl Bubble {
    pub(crate) fn waited_ms(&self, now: u64) -> u64 {
        now.saturating_sub(self.since)
    }
    /// Waiting a minute or more: the duration and the amber glow come out.
    pub(crate) fn long_wait(&self, now: u64) -> bool {
        self.phase == Phase::Waiting && self.waited_ms(now) >= LONG_WAIT_MS
    }
    fn alive(&self, now: u64) -> bool {
        now.saturating_sub(self.updated) < self.phase.life_ms()
    }
}

pub(crate) struct Agent {
    pub card: Option<Card>,
    pub bubble: Option<Bubble>,
}

pub(crate) static AGENT: Mutex<Agent> = Mutex::new(Agent { card: None, bubble: None });
/// The island is on and no full screen program has the display: a card can be seen.
pub(crate) static CAN_SHOW: AtomicBool = AtomicBool::new(false);
/// An interrupted session sends no "Stop": its status goes away by itself.
pub(crate) const STALE_MS: u64 = 600_000;
/// A click sooner than this after the card appeared was meant for something else.
pub(crate) const ARM_MS: u64 = 600;
/// Waiting this long is no longer "just asked": show the duration, glow amber.
pub(crate) const LONG_WAIT_MS: u64 = 60_000;

pub(crate) fn lock() -> std::sync::MutexGuard<'static, Agent> {
    AGENT.lock().unwrap_or_else(|e| e.into_inner())
}

/// The bubble at `now`, if a session has anything to say.
pub(crate) fn bubble(now: u64) -> Option<Bubble> {
    lock().bubble.as_ref().filter(|b| b.alive(now)).cloned()
}

/// The card's wait at `now`, when it has waited a minute or more.
pub(crate) fn card_long_wait(now: u64) -> Option<u64> {
    lock().card.as_ref().map(|c| now.saturating_sub(c.since)).filter(|&w| w >= LONG_WAIT_MS)
}

/// "1:23" for a wait, "1:02:03" past the hour.
pub(crate) fn wait_text(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// The click on the card: `allow`, `deny`, or "" for the terminal.
pub(crate) fn answer(decision: &'static str, now: u64) {
    let mut a = lock();
    if decision == "allow" && !a.card.as_ref().is_some_and(|c| c.fits && c.shown != 0 && now >= c.shown + ARM_MS) {
        return;
    }
    if let Some(c) = a.card.take() {
        let _ = c.reply.send(decision);
    }
}

/// Has an unelevated copy write the hooks, and waits a moment so the switch shows what came of it.
pub(crate) fn switch(on: bool) {
    let Ok(exe) = std::env::current_exe() else { return };
    if winrust_common::launch::executable_args(&exe, &["--claude-hooks", if on { "on" } else { "off" }]) {
        for _ in 0..40 {
            if hooks::installed() == on {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

/// The command lines of the hooks; true when `argv` was one of them and there is no bar to start.
pub(crate) fn command_line(argv: &[String]) -> bool {
    // `topbar --hook`: Claude Code's hook, run for every event: first, and nothing else
    if argv.get(1).is_some_and(|a| a == "--hook") {
        pipe::hook();
        return true;
    }
    // `topbar --claude-hooks on|off`: run with the user's rights by the settings window and the uninstaller
    if argv.get(1).is_some_and(|a| a == "--claude-hooks") {
        let exe = std::env::current_exe().ok().filter(|_| argv.get(2).is_some_and(|a| a == "on"));
        let done = hooks::path().ok_or_else(|| "USERPROFILE is not set".to_string()).and_then(|p| hooks::write(&p, exe.as_deref().and_then(|e| e.to_str())));
        if let Err(e) = done {
            unsafe { crate::MessageBoxW(std::ptr::null_mut(), crate::wide(&e).as_ptr(), crate::wide("topbar").as_ptr(), 0x30) };
            std::process::exit(1);
        }
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bubble_at(phase: Phase, since: u64, updated: u64) -> Bubble {
        Bubble { line: "p".into(), project: "p".into(), session: "s".into(), phase, since, updated }
    }

    #[test]
    fn a_long_wait_starts_at_a_minute() {
        let b = bubble_at(Phase::Waiting, 1_000, 1_000);
        assert!(!b.long_wait(60_999) && b.long_wait(61_000));
        assert!(!bubble_at(Phase::Working, 0, 0).long_wait(600_000), "only waiting glows");
        assert_eq!(wait_text(61_000), "1:01");
        assert_eq!(wait_text(3_723_000), "1:02:03");
    }

    #[test]
    fn done_and_failed_are_news_not_states() {
        assert!(bubble_at(Phase::Done, 0, 0).alive(5_999) && !bubble_at(Phase::Done, 0, 0).alive(6_000));
        assert!(bubble_at(Phase::Failed, 0, 0).alive(7_999) && !bubble_at(Phase::Failed, 0, 0).alive(8_000));
        assert!(Phase::Waiting.needs_me() && Phase::Done.needs_me() && Phase::Failed.needs_me() && !Phase::Working.needs_me());
    }
}
