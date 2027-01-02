//! The four slimming groups live in `winrust_common::tweaks` (one list for
//! debloat's apply/undo and Settings' per-item read-back). Here only the
//! service descriptions debloat prints, mapped from the shared names.

use crate::catalog::services;
pub(crate) use winrust_common::tweaks::{Reg, ai_regs, all_slim_regs as slim_regs, bing_regs, promo_regs, telemetry_regs};

fn named(group: &str) -> Vec<(&'static str, &'static str)> {
    let names = winrust_common::tweaks::slim_services(group);
    services().into_iter().filter(|s| names.contains(&s.0)).collect()
}
pub(crate) fn telemetry_services() -> Vec<(&'static str, &'static str)> { named("telemetry") }
pub(crate) fn ai_services() -> Vec<(&'static str, &'static str)> { named("ai") }
