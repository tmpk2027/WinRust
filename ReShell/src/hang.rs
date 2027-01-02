//! A window that stopped answering (the bar, or WinRust's desktop) is worse than one that
//! died: nothing restarts it, clicks queue up, and the desktop looks frozen for good. The
//! watchdog asks every 5 s; three hung answers in a row (~15 s, on top of the 5 s Windows
//! itself waits before calling a window hung) mean restart it. Restarts are capped like
//! crash restarts, and a stable stretch earns the tries back.

pub(crate) const HUNG_CHECKS: u32 = 3;
const MAX_RESTARTS: u32 = 3;
const STABLE_CHECKS: u32 = 12; // ~60 s answering again: the tries start over

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum HangAct {
    Nothing,
    /// Kill the hung process and start it again.
    Restart,
    /// It keeps hanging: kill it and fall back (taskbar / Explorer) instead of looping.
    GiveUp,
}

#[derive(Default)]
pub(crate) struct HangGuard {
    strikes: u32,
    restarts: u32,
    stable: u32,
    give_ups: u32,
    cooldown: u32, // checks to leave a given-up window alone before acting again
}

impl HangGuard {
    /// One look. `present`: the window exists; `hung`: Windows says it stopped answering.
    pub(crate) fn step(&mut self, present: bool, hung: bool) -> HangAct {
        if !present {
            self.strikes = 0;
            return HangAct::Nothing; // gone is the crash guard's job, not this one
        }
        if !hung {
            self.strikes = 0;
            self.cooldown = 0;
            self.stable += 1;
            if self.stable >= STABLE_CHECKS {
                self.restarts = 0;
                self.give_ups = 0;
            }
            return HangAct::Nothing;
        }
        if self.cooldown > 0 {
            // given up on recently: killing and falling back every 15 s is its own
            // loop (the two guardians fought this way); wait, with a capped backoff
            self.cooldown -= 1;
            self.strikes = 0;
            return HangAct::Nothing;
        }
        self.stable = 0;
        self.strikes += 1;
        if self.strikes < HUNG_CHECKS {
            return HangAct::Nothing;
        }
        self.strikes = 0;
        if self.restarts >= MAX_RESTARTS {
            self.give_ups = self.give_ups.saturating_add(1);
            self.cooldown = (6u32 << self.give_ups.saturating_sub(1).min(4)).min(96); // 30 s, 60 s, 2, 4, then 8 min at most
            return HangAct::GiveUp;
        }
        self.restarts += 1;
        HangAct::Restart
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_hung_checks_restart_it() {
        let mut g = HangGuard::default();
        assert_eq!(g.step(true, true), HangAct::Nothing);
        assert_eq!(g.step(true, true), HangAct::Nothing);
        assert_eq!(g.step(true, false), HangAct::Nothing, "answering again clears the strikes");
        assert_eq!(g.step(true, true), HangAct::Nothing);
        assert_eq!(g.step(true, true), HangAct::Nothing);
        assert_eq!(g.step(true, true), HangAct::Restart);
    }

    #[test]
    fn a_window_that_keeps_hanging_is_given_up() {
        let mut g = HangGuard::default();
        let mut restarts = 0;
        for _ in 0..60 {
            if g.step(true, true) == HangAct::Restart {
                restarts += 1;
            }
        }
        assert_eq!(restarts, MAX_RESTARTS);
        assert_eq!(g.step(true, true), HangAct::Nothing);
        assert_eq!(g.step(true, true), HangAct::Nothing);
        assert_eq!(g.step(true, true), HangAct::GiveUp);
    }

    #[test]
    fn giving_up_is_not_a_kill_loop() {
        let mut g = HangGuard::default();
        let mut give_ups = 0;
        for _ in 0..400 {
            if g.step(true, true) == HangAct::GiveUp {
                give_ups += 1;
            }
        }
        // 400 checks is ~33 minutes of a permanently hung window: a handful of
        // give-ups with growing waits, not one every three checks
        assert!((2..=8).contains(&give_ups), "give_ups={give_ups}");
    }

    #[test]
    fn gone_is_not_hung_and_stable_earns_tries_back() {
        let mut g = HangGuard::default();
        for _ in 0..10 {
            assert_eq!(g.step(false, true), HangAct::Nothing);
        }
        for _ in 0..HUNG_CHECKS {
            g.step(true, true);
        }
        for _ in 0..STABLE_CHECKS {
            g.step(true, false);
        }
        for _ in 0..HUNG_CHECKS - 1 {
            assert_eq!(g.step(true, true), HangAct::Nothing);
        }
        assert_eq!(g.step(true, true), HangAct::Restart, "tries were earned back");
    }
}
