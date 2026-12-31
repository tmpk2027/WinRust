//! Processes page as a parent/child tree (the "Tree view" toggle): every
//! process once, children indented under their parent, siblings sorted by
//! the chosen column. Values are the process's own, not the subtree's sum.
use crate::data::*;
use std::collections::{HashMap, HashSet};
use super::{
    Row,
    build::BuildCtx,
    rows::{child_name, proc_row, sort_rows},
    search::Query,
};

/// Parent of each process, or None for a root. A parent that is gone, is the
/// process itself, or started after it (a reused PID) is no parent; cycles
/// in the snapshot are broken by treating the repeated process as a root.
pub(super) fn parents(procs: &[Proc]) -> HashMap<u32, Option<u32>> {
    let by_pid: HashMap<u32, &Proc> = procs.iter().map(|p| (p.pid, p)).collect();
    let mut out: HashMap<u32, Option<u32>> = HashMap::new();
    for p in procs {
        let parent = by_pid.get(&p.ppid).filter(|par| par.pid != p.pid && par.start_time <= p.start_time).map(|par| par.pid);
        out.insert(p.pid, parent);
    }
    // break cycles: walking up from any process must end
    for p in procs {
        let (mut cur, mut seen) = (p.pid, HashSet::new());
        while let Some(Some(next)) = out.get(&cur) {
            if !seen.insert(cur) {
                out.insert(p.pid, None);
                break;
            }
            cur = *next;
        }
    }
    out
}

pub(super) fn tree_rows(d: &Data, c: &BuildCtx, query: &Query, searching: bool) -> Vec<Row> {
    let parent_of = parents(&d.procs);
    let by_pid: HashMap<u32, &Proc> = d.procs.iter().map(|p| (p.pid, p)).collect();
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut roots: Vec<u32> = vec![];
    for p in &d.procs {
        match parent_of.get(&p.pid).copied().flatten() {
            Some(par) => children.entry(par).or_default().push(p.pid),
            None => roots.push(p.pid),
        }
    }
    // A search keeps the matches and the chain of parents above them.
    let keep: HashSet<u32> = if searching {
        let mut keep = HashSet::new();
        for p in d.procs.iter().filter(|p| query.finds(p)) {
            let mut cur = Some(p.pid);
            while let Some(pid) = cur {
                if !keep.insert(pid) {
                    break;
                }
                cur = parent_of.get(&pid).copied().flatten();
            }
        }
        keep
    } else {
        d.procs.iter().map(|p| p.pid).collect()
    };

    fn walk(
        d: &Data, c: &BuildCtx, by_pid: &HashMap<u32, &Proc>, children: &HashMap<u32, Vec<u32>>,
        keep: &HashSet<u32>, searching: bool, pids: &[u32], depth: u8, out: &mut Vec<Row>,
    ) {
        // siblings in the column order: build their rows, sort, then descend
        let mut level: Vec<(u32, Row)> = pids
            .iter()
            .copied()
            .filter(|pid| keep.contains(pid))
            .filter_map(|pid| by_pid.get(&pid).map(|p| (pid, p)))
            .map(|(pid, p)| {
                let kids = children.get(&pid).map_or(0, |k| k.iter().filter(|k| keep.contains(k)).count());
                let key = format!("tree:{pid}");
                // expanded by default; the expanded set holds the collapsed
                // ones here, so a fresh tree shows the whole structure
                let expanded = kids > 0 && (searching || !c.expanded.contains(&key));
                let name = format!("{} · PID {}", child_name(d, p), pid);
                (pid, proc_row(d, key, depth, name, &[p], kids > 0, expanded))
            })
            .collect();
        sort_rows(&mut level, &c.sort, |(_, r)| r);
        for (pid, row) in level {
            let expanded = row.expanded;
            out.push(row);
            if expanded && depth < 24 {
                if let Some(kids) = children.get(&pid) {
                    walk(d, c, by_pid, children, keep, searching, kids, depth + 1, out);
                }
            }
        }
    }

    let mut out = vec![];
    walk(d, c, &by_pid, &children, &keep, searching, &roots, 0, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store;

    fn proc(pid: u32, ppid: u32, name: &str, start: u64) -> Proc {
        Proc {
            pid, ppid, name: name.into(), exe: None, cmd: String::new(), start_time: start, cpu: 0.0, avg: 0.0,
            mem: 0, commit: 0, disk: 0.0, net: 0.0, gpu: 0.0, reasons: vec![], title: None, user: String::new(),
        }
    }

    fn rows(d: &Data, search: &str, expanded: &HashSet<String>) -> Vec<Row> {
        let q = search.to_lowercase();
        let ctx = BuildCtx { page: crate::model::Page::Processes, search: &q, expanded, sort: vec![(0, false)] };
        tree_rows(d, &ctx, &Query::new(d, &q), !q.is_empty())
    }

    #[test]
    fn tree_indents_children_and_collapses() {
        let mut d = Data::new(store::Settings::default());
        d.procs = vec![proc(1, 0, "a.exe", 10), proc(2, 1, "b.exe", 20), proc(3, 2, "c.exe", 30), proc(4, 99, "d.exe", 10)];
        let all = rows(&d, "", &HashSet::new());
        let shape: Vec<(u32, u8, bool)> = all.iter().map(|r| (r.pids[0], r.depth, r.expandable)).collect();
        assert_eq!(shape, [(1, 0, true), (2, 1, true), (3, 2, false), (4, 0, false)]);
        // collapsing a (its key enters the set) hides the whole subtree
        let collapsed = rows(&d, "", &HashSet::from(["tree:1".to_string()]));
        assert_eq!(collapsed.iter().map(|r| r.pids[0]).collect::<Vec<_>>(), [1, 4]);
        assert!(!collapsed[0].expanded);
    }

    #[test]
    fn reused_parent_pid_and_cycles_become_roots_and_search_keeps_ancestors() {
        let mut d = Data::new(store::Settings::default());
        // 2's "parent" 1 started later: a reused PID, not a parent. 3<->4 cycle.
        d.procs = vec![proc(1, 0, "a.exe", 50), proc(2, 1, "b.exe", 20), proc(3, 4, "c.exe", 10), proc(4, 3, "d.exe", 10)];
        let par = parents(&d.procs);
        assert_eq!(par[&2], None);
        assert!(par[&3].is_none() || par[&4].is_none(), "the cycle is broken: {par:?}");
        assert_eq!(rows(&d, "", &HashSet::new()).len(), 4, "every process exactly once");

        d.procs = vec![proc(1, 0, "a.exe", 10), proc(2, 1, "b.exe", 20), proc(3, 2, "needle.exe", 30), proc(4, 0, "z.exe", 10)];
        let found = rows(&d, "needle", &HashSet::new());
        assert_eq!(found.iter().map(|r| r.pids[0]).collect::<Vec<_>>(), [1, 2, 3], "ancestors stay, others go");
    }
}
