//! CPU / memory / GPU one-click performance group: the registry list lives
//! in `winrust_common::tweaks::perf_regs` (one list for debloat's apply/undo
//! and Settings' per-item read-back, like the slimming groups). Applying
//! also purges the standby list once (apply.rs); every value is journaled
//! before it changes, so one click restores them all. Deliberately not
//! touched: Spectre/Meltdown mitigations, VBS/HVCI (its own opt-in group),
//! SysMain, timer-resolution and other placebo or security-lowering
//! tweaks, and working-set trimming (faults pages back in: slower).

pub(crate) use winrust_common::tweaks::perf_regs;
