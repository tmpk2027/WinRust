//! The elevated helper entry point (split out of main.rs).
use crate::{startup, sys};

/// The elevated helper (`--winrust-admin …`): one UAC prompt from the
/// unelevated window retries exactly the action that was refused, then
/// exits. Allowlisted: end picked processes (PID + start time, identity
/// re-checked in `end_checked`), start/stop one service, enable/disable
/// one startup entry by its key. Never opens a window, never prompts
/// again, never goes through the scheduled task.
pub fn run(args: &[String]) -> i32 {
    if !sys::is_admin() {
        return 5;
    }
    match args {
        [op, targets @ ..] if op == "end" && !targets.is_empty() && targets.len() <= 256 => {
            let mut failed = 0;
            for t in targets {
                let Some((pid, start)) = t.split_once(':').and_then(|(p, s)| Some((p.parse::<u32>().ok()?, s.parse::<u64>().ok()?))) else { return 2 };
                match sys::end_checked(pid, start, None) {
                    Ok(()) | Err(87) => {}
                    Err(_) => failed += 1,
                }
            }
            i32::from(failed > 0)
        }
        [op, action, name @ ..] if op == "service" && matches!(action.as_str(), "start" | "stop") && !name.is_empty() => {
            i32::from(sys::service_ctl(&name.join(" "), action == "start").is_err())
        }
        [op, on, key @ ..] if op == "startup" && matches!(on.as_str(), "0" | "1") && !key.is_empty() => {
            let key = key.join(" ");
            let want = on == "1";
            let Some(item) = startup::list().into_iter().find(|i| i.key() == key) else { return 1 };
            if startup::set_enabled(&item, want).is_err() {
                return 1;
            }
            // read back: the entry really flipped
            i32::from(!startup::list().iter().any(|i| i.key() == key && i.enabled == want))
        }
        _ => 2,
    }
}
