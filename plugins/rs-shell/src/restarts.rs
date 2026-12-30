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
/// install could not clear it, or an app that restarts it): ending it every poll tick made the native desktop and
/// taskbar flash open and closed about once a second. Two returns inside half a minute mean something respawns it,
/// so it is left alone for a long pause instead of fighting it; one stray is still ended at once.
pub(crate) struct StrayGuard { kills: u32, since: Instant, paused_until: Option<Instant>, logged: bool }

impl StrayGuard {
    pub(crate) fn new(now: Instant) -> Self { Self { kills: 0, since: now, paused_until: None, logged: false } }

    /// A stray shell Explorer is present: true = end it now, false = leave it (it keeps coming back).
    /// `log_once` is set on the first refused tick of a pause, so the caller can say why once.
    pub(crate) fn may_kill(&mut self, now: Instant, log_once: &mut bool) -> bool {
        if let Some(until) = self.paused_until {
            if now < until {
                *log_once = !self.logged;
                self.logged = true;
                return false;
            }
            *self = Self::new(now);
        }
        if now.duration_since(self.since) > Duration::from_secs(30) { *self = Self::new(now); }
        self.kills += 1;
        if self.kills > 2 {
            self.paused_until = Some(now + Duration::from_secs(900));
            self.logged = false;
            return self.may_kill(now, log_once);
        }
        true
    }

    /// No stray present: a quiet spell clears the count, so rare strays never add up to a pause.
    pub(crate) fn absent(&mut self, now: Instant) {
        if self.paused_until.is_none() && now.duration_since(self.since) > Duration::from_secs(30) { *self = Self::new(now); }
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
    fn a_respawning_shell_explorer_is_left_alone_instead_of_flashing() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let (mut g, mut log) = (StrayGuard::new(t), false);
        assert!(g.may_kill(at(1), &mut log) && g.may_kill(at(3), &mut log), "the first strays are ended at once");
        assert!(!g.may_kill(at(5), &mut log) && log, "the third return in half a minute starts the pause, logged once");
        log = false;
        assert!(!g.may_kill(at(60), &mut log) && !log, "still paused, not logged again");
        assert!(g.may_kill(at(5 + 901), &mut log), "after the pause it is tried again");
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
