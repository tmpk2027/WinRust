use crate::*;

/// The file behind a result row, when it has one: an Apps folder app's program (a Store
/// app has none a runas/reveal could use), a content hit's file, else the row itself.
pub(crate) fn menu_target(row: &str) -> Option<String> {
    if let Some((.., act)) = quick::split(row) {
        return act.strip_prefix("file:").map(str::to_string);
    }
    match winrust_common::apps::id_of(row) {
        Some(id) => winrust_common::apps::program_path(id),
        None => Some(row.to_string()),
    }
}

fn runnable(path: &str) -> bool {
    let ext = path.rsplit('.').next().unwrap_or_default();
    ["exe", "bat", "cmd", "lnk", "msc", "cpl", "com", "ps1"].iter().any(|e| ext.eq_ignore_ascii_case(e))
}

/// Which menu items a row offers. An app with a program gets run-as-administrator, show
/// in folder and copy path like a file; a Store app without one gets none of those
/// rather than entries that do nothing. A content hit gets open/show/copy, and
/// run-as-administrator only when its file can run.
pub(crate) fn menu_items(row: &str) -> Vec<usize> {
    if quick::split(row).is_some() {
        return match menu_target(row) {
            Some(file) if runnable(&file) => vec![0, 1, 2, 3],
            Some(_) => vec![0, 2, 3],
            None => vec![],
        };
    }
    if winrust_common::apps::id_of(row).is_some() {
        return if menu_target(row).is_some() { vec![0, 1, 2, 3, 4, 5] } else { vec![0, 4, 5] };
    }
    (0..menu_labels().len()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runnable_files_only_get_run_as_administrator() {
        assert!(runnable(r"C:\Tools\app.EXE") && runnable(r"C:\Tools\x.lnk"));
        assert!(!runnable(r"C:\Docs\notes.txt") && !runnable(r"C:\Docs\noext"));
    }
}
