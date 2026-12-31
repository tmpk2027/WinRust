//! How often a program that keeps dying is started again.
use std::time::{Duration, Instant};

/// So many starts are allowed within `WINDOW`; rare crashes do not add up.
const MAX: u32 = 3;
const WINDOW: Duration = Duration::from_secs(120);
/// How long the desktop is left alone after that.
pub(crate) const PAUSE: Duration = Duration::from_secs(300);

pub(crate) struct Restarts { starts: u32, since: Instant }

impl Restarts {
    pub(crate) fn new(now: Instant) -> Self { Self { starts: 0, since: now } }

    /// Counts one more start, failed ones too; false = it keeps dying, do not start it.
    pub(crate) fn allow(&mut self, now: Instant) -> bool {
        if now.duration_since(self.since) > WINDOW { *self = Self::new(now); }
        self.starts += 1;
        self.starts <= MAX
    }
}

/// A shell Explorer that keeps coming back after we end it (Winlogon AutoRestartShell still on because a per-user
/// install could not clear it, or an app that restarts it). It is NEVER left alone visible — that was the native
/// desktop/taskbar popping up by itself and staying. Its windows are hidden at creation (shell::watch_stray_windows)
/// and it is ended again here, with a growing gap so a respawn loop cannot spin the CPU: 0 s, 1 s, 2 s, then 5 s.
pub(crate) struct StrayGuard { kills: u32, last_kill: Option<Instant>, logged: bool }

impl StrayGuard {
    pub(crate) fn new(_now: Instant) -> Self { Self { kills: 0, last_kill: None, logged: false } }

    /// A stray shell Explorer is present: true = end it now, false = wait out the backoff gap (it stays hidden).
    /// `log_once` is set once when the respawn loop is first noticed.
    pub(crate) fn may_kill(&mut self, now: Instant, log_once: &mut bool) -> bool {
        let gap = match self.kills { 0 | 1 => Duration::ZERO, 2 => Duration::from_secs(1), 3 => Duration::from_secs(2), _ => Duration::from_secs(5) };
        if self.last_kill.is_some_and(|t| now.duration_since(t) < gap) { return false; }
        self.kills += 1;
        self.last_kill = Some(now);
        if self.kills == 3 { *log_once = !self.logged; self.logged = true; }
        true
    }

    /// No stray present for a while: a quiet spell clears the count, so rare strays never add up to a backoff.
    pub(crate) fn absent(&mut self, now: Instant) {
        if self.last_kill.is_some_and(|t| now.duration_since(t) > Duration::from_secs(30)) { *self = Self::new(now); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_starts_in_two_minutes_and_then_no_more() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let mut r = Restarts::new(t);
        assert!([6, 12, 18].into_iter().all(|s| r.allow(at(s))));
        assert!(!r.allow(at(24)));
        assert!(r.allow(at(121)), "a new window: counted from the start");
    }

    #[test]
    fn a_respawning_shell_explorer_is_never_left_visible() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let (mut g, mut log) = (StrayGuard::new(t), false);
        assert!(g.may_kill(at(1), &mut log) && g.may_kill(at(2), &mut log), "the first strays are ended at once");
        assert!(g.may_kill(at(3), &mut log) && log, "the third return is logged once and still ended");
        assert!(!g.may_kill(at(4), &mut log), "backoff gap: hidden, not left visible");
        assert!(g.may_kill(at(5), &mut log), "ended again after the gap, never a 15-minute leave-alone");
        assert!(g.may_kill(at(10), &mut log) && g.may_kill(at(15), &mut log), "keeps ending it every 5 s at most");
    }

    #[test]
    fn rare_strays_never_pause() {
        let t = Instant::now();
        let (mut g, mut log) = (StrayGuard::new(t), false);
        for i in 1..20 {
            assert!(g.may_kill(t + Duration::from_secs(i * 600), &mut log));
            g.absent(t + Duration::from_secs(i * 600 + 60));
        }
    }

    #[test]
    fn rare_crashes_never_stop_it() {
        let t = Instant::now();
        let mut r = Restarts::new(t);
        assert!((1..20).all(|i| r.allow(t + Duration::from_secs(i * 60 * 10))));
    }
}
