//! Layout, texts and the flowing colour strip of the "Who is using this file" window (mod.rs).
use super::Owner;
use crate::*;
use winrust_common::style::{mix, rgb};

pub(super) const ROW: i32 = 38;

pub(crate) fn label() -> &'static str {
    t!("Кто использует этот файл", "Who is using this file", zh: "谁占用了这个文件", tw: "誰佔用了這個檔案")
}

pub(super) struct Lay { pub(super) title: RECT, pub(super) path: RECT, pub(super) list: RECT, pub(super) status: RECT, pub(super) buttons: [RECT; 3] }

pub(super) fn lay(w: i32, h: i32) -> Lay {
    let (p, bw) = (ui::sc(18), [ui::sc(104), ui::sc(152), ui::sc(88)]);
    let by = h - ui::sc(52);
    let mut x = w - p;
    let mut buttons = [RECT::default(); 3];
    for (i, width) in bw.iter().enumerate().rev() {
        buttons[i] = RECT { left: x - width, top: by, right: x, bottom: by + ui::sc(36) };
        x -= width + ui::sc(10);
    }
    Lay {
        title: RECT { left: p, top: ui::sc(14), right: w - p, bottom: ui::sc(42) },
        path: RECT { left: p, top: ui::sc(42), right: w - p, bottom: ui::sc(64) },
        list: RECT { left: p, top: ui::sc(74), right: w - p, bottom: h - ui::sc(98) },
        status: RECT { left: p, top: h - ui::sc(92), right: w - p, bottom: h - ui::sc(60) },
        buttons,
    }
}

pub(super) fn visible(l: &Lay) -> usize { ((l.list.bottom - l.list.top) / ui::sc(ROW)).max(1) as usize }

pub(super) fn searching() -> String {
    t!("Поиск программ, использующих файл…", "Looking for apps using this file…", zh: "正在查找占用程序…", tw: "正在尋找佔用程式…").into()
}

pub(super) fn name_of(owner: &Owner) -> String {
    if owner.name.trim().is_empty() { { let pid = owner.id.pid; format!("PID {pid}") } } else { owner.name.clone() }
}

/// The flowing strip: a colour wheel sliding sideways, frozen when Windows animations are off.
pub(super) fn flow(phase: u32, t: f32) -> u32 {
    let wheel = [rgb(64, 156, 255), rgb(168, 85, 247), rgb(236, 72, 153), rgb(34, 211, 238)];
    let pos = (t * 4.0 + phase as f32 * 0.03).rem_euclid(4.0);
    let i = pos as usize % 4;
    mix(wheel[i], wheel[(i + 1) % 4], pos.fract())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flow_stays_a_colour_and_moves() {
        assert_ne!(flow(0, 0.0), flow(10, 0.0));
        assert_eq!(flow(0, 0.0), flow(0, 1.0)); // wraps around the strip
    }

    #[test]
    fn buttons_sit_inside_the_window_in_order() {
        let l = lay(540, 420);
        assert!(l.buttons[0].right <= l.buttons[1].left && l.buttons[1].right <= l.buttons[2].left);
        assert!(l.buttons[2].right <= 540 && l.list.bottom < l.status.top && l.status.bottom < l.buttons[0].top);
    }
}
