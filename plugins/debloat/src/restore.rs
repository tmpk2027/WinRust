use crate::catalog::{UPD_TASKS, WINGET_TASK, regs, services, upd_services};
use crate::probe::{
    hosts_path, ps, psq, ps_timeout, read_hosts, reg_is_user, reg_set, run, starts_with_any,
    strip_block, task_enabled, write_hosts,
};
use winrust_common::{
    reg,
    tweaks::{TELEMETRY_TASKS, bg_regs, ntfs_regs, vbs_regs},
};

pub(crate) enum UndoEntry<'a> {
    Service { name: &'a str, mode: &'a str },
    Registry { key: &'a str, value: &'a str, previous: &'a str },
    EnableTask(&'a str),
    DeleteTask(&'a str),
    DefenderExclusion { kind: &'static str, value: &'a str },
    HostsBlock,
}

pub(crate) fn parse_undo_line(line: &str) -> Option<UndoEntry<'_>> {
    if line.contains('\0') {
        return None;
    }
    let fields: Vec<_> = line.split('|').collect();
    let present = |field: &str| !field.trim().is_empty();
    Some(match fields.as_slice() {
        ["svc", name, mode @ ("auto" | "delayed-auto" | "demand" | "disabled")] if present(name) => {
            UndoEntry::Service { name, mode }
        }
        ["reg", key, value, previous] if present(key) && present(value)
            && (*previous == "-" || previous.parse::<u32>().is_ok()) =>
        {
            UndoEntry::Registry { key, value, previous }
        }
        ["task", name] if present(name) => UndoEntry::EnableTask(name),
        ["newtask", name] if present(name) => UndoEntry::DeleteTask(name),
        ["mpx", "path", value] if present(value) => UndoEntry::DefenderExclusion { kind: "Path", value },
        ["mpx", "proc", value] if present(value) => UndoEntry::DefenderExclusion { kind: "Process", value },
        ["hosts", "block"] => UndoEntry::HostsBlock,
        _ => return None,
    })
}

fn delete_saved_value(key: &str, value: &str) -> bool {
    let target = reg::user_path(key);
    if target != key {
        // A user's unloaded hive does not prove that the backed-up value is absent.
        let hive = target.splitn(3, '\\').take(2).collect::<Vec<_>>().join("\\");
        if !reg::exists(&hive, None) {
            return false;
        }
    }
    reg::delete_value(&target, value)
}

pub(crate) fn powershell_confirms_absence((ok, output): (bool, String)) -> bool {
    ok && output.trim() == "absent"
}

pub(crate) fn task_is_missing(path: &str, powershell: impl FnOnce(&str) -> (bool, String)) -> bool {
    let Some((folder, task)) = path.rsplit_once('\\') else { return false };
    if task.is_empty() {
        return false;
    }
    let folder = psq(if folder.is_empty() { r"\" } else { folder });
    let task = psq(task);
    // Ask for the exact task. Only file/path-not-found from the lookup proves absence.
    let script = format!(
        "$s=New-Object -ComObject Schedule.Service -ErrorAction Stop; $s.Connect(); \
         try {{ $null=$s.GetFolder({folder}).GetTask({task}) }} catch {{ \
             $e=$_.Exception; while ($null -ne $e) {{ \
                 if ($e.HResult -eq -2147024894 -or $e.HResult -eq -2147024893) {{ 'absent'; return }} \
                 $e=$e.InnerException \
             }}; throw \
         }}"
    );
    powershell_confirms_absence(powershell(&script))
}

pub(crate) fn restore_defender_exclusion(
    kind: &str,
    value: &str,
    mut powershell: impl FnMut(&str) -> (bool, String),
) -> bool {
    let value = psq(value);
    if powershell(&format!("Remove-MpPreference -ErrorAction Stop -Exclusion{kind} {value}")).0 {
        return true;
    }

    // A prior attempt can have removed it. A hidden or unverifiable list cannot prove absence.
    powershell_confirms_absence(powershell(&format!(
        "$p=Get-MpPreference -ErrorAction Stop; \
         if ($null -ne $p) {{ \
             $visibility = $p.PSObject.Properties['HideExclusionsFromLocalAdmins']; \
             if ($null -ne $visibility -and $null -ne $visibility.Value -and $visibility.Value -eq 0 \
                 -and $p.Exclusion{kind} -notcontains {value}) {{ 'absent' }} \
         }}"
    )))
}

/// An undo file could have been planted (the per-user one is user-writable, and
/// the protected one predates its ACL): only what debloat itself changes is put back.
pub(crate) fn known(entry: &UndoEntry<'_>) -> bool {
    match *entry {
        UndoEntry::Service { name, .. } => services().iter().chain(&upd_services()).any(|s| s.0.eq_ignore_ascii_case(name)),
        // debloat up to 0.8.8 wrote SubscribedContent-<id>Value, a name Windows does not read: its undo files must still work
        UndoEntry::Registry { key, value, .. } if value.starts_with("SubscribedContent-") && value.ends_with("Value") => known(&UndoEntry::Registry { key, value: &value.replace("Value", "Enabled"), previous: "-" }),
        UndoEntry::Registry { key, value, .. } => regs().into_iter().chain(ntfs_regs()).chain(bg_regs()).chain(vbs_regs()).chain(crate::slim::slim_regs()).chain(crate::perf::perf_regs()).any(|r| r.0.eq_ignore_ascii_case(key) && r.1.eq_ignore_ascii_case(value)),
        UndoEntry::EnableTask(name) => starts_with_any(name, UPD_TASKS) || starts_with_any(name, TELEMETRY_TASKS),
        UndoEntry::DeleteTask(name) => name == WINGET_TASK,
        UndoEntry::DefenderExclusion { .. } | UndoEntry::HostsBlock => true,
    }
}

/// A system entry: restoring it changes more than the signed-in user's own
/// hive, so it may only be replayed from the administrator-protected journal
/// by an elevated run. HKCU registry entries are the per-user part.
pub(crate) fn entry_is_system(entry: &UndoEntry<'_>) -> bool {
    match entry {
        UndoEntry::Registry { key, .. } => !reg_is_user(key),
        _ => true,
    }
}

/// Restores one entry of the per-user journal. That file is user-writable, so
/// system entries in it are never replayed — not even by an elevated undo,
/// where a planted line could otherwise drive an arbitrary service mode or
/// HKLM value back in. The allowlist in `known` still applies to HKCU lines.
pub(crate) fn restore_user_entry(entry: UndoEntry<'_>) -> bool {
    !entry_is_system(&entry) && restore_entry(entry)
}

pub(crate) fn restore_entry(entry: UndoEntry<'_>) -> bool {
    if !known(&entry) {
        return false;
    }
    match entry {
        // the program was uninstalled since and took its service along: nothing to put back
        UndoEntry::Service { name, mode } => winrust_common::svc::set_start(name, mode) || !winrust_common::svc::exists(name),
        UndoEntry::Registry { key, value, previous: "-" } => delete_saved_value(key, value),
        UndoEntry::Registry { key, value, previous } => {
            previous.parse().is_ok_and(|data| reg_set(key, value, data))
        }
        UndoEntry::EnableTask(name) => {
            run("schtasks.exe", &["/change", "/tn", name, "/enable"]).0 || task_enabled(name) == Some(true) || task_is_missing(name, |script| ps_timeout(script, 30))
        }
        UndoEntry::DeleteTask(name) => {
            run("schtasks.exe", &["/delete", "/tn", name, "/f"]).0 || task_is_missing(name, |script| ps_timeout(script, 30))
        }
        // Defender was removed from Windows: its cmdlets are gone too, only the registry can still hold the exclusion
        UndoEntry::DefenderExclusion { kind, value } if !winrust_common::svc::exists("WinDefend") => {
            let key = if kind == "Path" { "Paths" } else { "Processes" };
            reg::delete_value(&format!(r"HKLM\SOFTWARE\Microsoft\Windows Defender\Exclusions\{key}"), value)
        }
        UndoEntry::DefenderExclusion { kind, value } => restore_defender_exclusion(kind, value, ps),
        UndoEntry::HostsBlock => {
            let path = hosts_path();
            let ok = read_hosts(&path).is_ok_and(|text| {
                let new = strip_block(&text);
                new == text || write_hosts(&path, &new).is_ok() // without the block there is nothing to undo
            });
            let _ = run("ipconfig.exe", &["/flushdns"]);
            ok
        }
    }
}

