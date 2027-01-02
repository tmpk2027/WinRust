//! Per-item read-back of the four slimming groups: every registry value and
//! service of the shared `winrust_common::tweaks` lists is checked on its own,
//! so a switch shows "disabled" only when the whole group really is, and a
//! partial result names the items that did not take. (The old reading rested
//! on one sentinel value per group: one value set by anything read as the
//! whole group disabled.)

use super::*;

/// The four groups in row order.
pub(crate) const GROUPS: [&str; 4] = ["promo", "telemetry", "ai", "bing"];

/// One item of a group as it stands now: its plain label and whether it is
/// in the disabled state the group wants.
pub(crate) fn items(i: usize) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = winrust_common::tweaks::slim_regs(GROUPS[i])
        .into_iter()
        .map(|(key, value, data, why)| {
            let now = match key.split_once('\\') {
                Some(("HKCU", rest)) => sys::dword(HKEY_CURRENT_USER, rest, value),
                Some(("HKLM", rest)) => sys::dword(HKEY_LOCAL_MACHINE, rest, value),
                _ => None,
            };
            (why.to_string(), now == Some(data))
        })
        .collect();
    for svc in winrust_common::tweaks::slim_services(GROUPS[i]) {
        // a service this Windows does not have needs no disabling
        let done = matches!(winrust_common::svc::start_mode(svc), None | Some("disabled"));
        out.push((svc.to_string(), done));
    }
    out
}

/// (done, total, labels of the items not in the disabled state)
pub(crate) fn state(i: usize) -> (usize, usize, Vec<String>) {
    summarize(&items(i))
}

pub(crate) fn summarize(items: &[(String, bool)]) -> (usize, usize, Vec<String>) {
    let missing: Vec<String> = items.iter().filter(|(_, done)| !done).map(|(label, _)| label.clone()).collect();
    (items.len() - missing.len(), items.len(), missing)
}

/// The whole group disabled — every item, not a sentinel.
pub(crate) fn group_on(i: usize) -> bool {
    let (done, total, _) = state(i);
    total > 0 && done == total
}

/// What a switch click does, from the real state and whether our undo
/// journal holds a record for the group.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Click {
    /// Fully disabled by us: restore from the journal.
    Undo,
    /// Not (fully) disabled: apply, completing whatever is missing. With a
    /// journal already there, only the newly changed items are recorded.
    Apply,
    /// Fully disabled but not by us: no restore record exists here.
    External,
}

pub(crate) fn click(done: usize, total: usize, journaled: bool) -> Click {
    if total > 0 && done == total {
        if journaled { Click::Undo } else { Click::External }
    } else {
        Click::Apply
    }
}

/// The first few missing labels for a receipt, with the rest counted.
pub(crate) fn name_missing(missing: &[String]) -> String {
    const SHOW: usize = 4;
    let mut s = missing.iter().take(SHOW).cloned().collect::<Vec<_>>().join("、");
    if missing.len() > SHOW {
        s += &format!("… (+{})", missing.len() - SHOW);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_is_on_only_when_every_item_is() {
        let items = vec![("a".to_string(), true), ("b".to_string(), false), ("c".to_string(), true)];
        assert_eq!(summarize(&items), (2, 3, vec!["b".to_string()]));
        assert_eq!(summarize(&[]), (0, 0, Vec::new()));
    }

    #[test]
    fn a_click_completes_a_partial_group_and_only_undoes_a_full_one() {
        assert_eq!(click(20, 20, true), Click::Undo);
        assert_eq!(click(20, 20, false), Click::External); // disabled outside: no record to restore from
        assert_eq!(click(19, 20, true), Click::Apply); // journal exists but an item came back: complete it
        assert_eq!(click(1, 20, false), Click::Apply); // one sentinel set is not the group
        assert_eq!(click(0, 20, false), Click::Apply);
    }

    #[test]
    fn missing_items_are_named_with_the_rest_counted() {
        let m: Vec<String> = (0..7).map(|i| format!("item{i}")).collect();
        assert_eq!(name_missing(&m), "item0、item1、item2、item3… (+3)");
        assert_eq!(name_missing(&m[..2]), "item0、item1");
    }
}
