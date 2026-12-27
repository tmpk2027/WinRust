//! Adding, editing and reordering the steps of the selected flow.
use super::labels::{kind_hint, kind_label};
use super::model::{Kind, Step};
use super::{DATA, refresh_steps, save, sel_flow, sel_step};
use crate::gui::{HWND, prompt, prompt_lines};

fn ask_step(h: HWND, kind: Kind, initial: &str) -> Option<String> {
    let title = format!("{} — {}", kind_label(kind), kind_hint(kind));
    let value = if kind == Kind::Type || kind == Kind::Copy {
        prompt_lines(h, &title, initial)?
    } else {
        prompt(h, &title, initial)?
    };
    let value = value.replace("\r\n", "\n");
    (!value.trim().is_empty() || kind == Kind::Type).then_some(value)
}

pub(super) fn add_step(h: HWND, kind: Kind) {
    let Some(at) = sel_flow() else { return };
    let initial = match kind {
        Kind::Wait => "500",
        Kind::Keys => "ctrl+",
        _ => "",
    };
    let Some(value) = ask_step(h, kind, initial) else { return };
    let after = sel_step().map_or(usize::MAX, |i| i + 1);
    let at_step = DATA.with_borrow_mut(|flows| {
        let steps = &mut flows[at].steps;
        let pos = after.min(steps.len());
        steps.insert(pos, Step { kind, value });
        pos
    });
    save();
    refresh_steps(at_step);
}

pub(super) fn edit_step(h: HWND) {
    let (Some(at), Some(i)) = (sel_flow(), sel_step()) else { return };
    let Some(step) = DATA.with_borrow(|flows| flows.get(at).and_then(|f| f.steps.get(i)).cloned()) else { return };
    let Some(value) = ask_step(h, step.kind, &step.value) else { return };
    DATA.with_borrow_mut(|flows| flows[at].steps[i].value = value);
    save();
    refresh_steps(i);
}

pub(super) fn move_step(delta: isize) {
    let (Some(at), Some(i)) = (sel_flow(), sel_step()) else { return };
    let j = i as isize + delta;
    let moved = DATA.with_borrow_mut(|flows| {
        let steps = &mut flows[at].steps;
        if j < 0 || j as usize >= steps.len() {
            return false;
        }
        steps.swap(i, j as usize);
        true
    });
    if moved {
        save();
        refresh_steps(j as usize);
    }
}

