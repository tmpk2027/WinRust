use crate::catalog::{BLOCK, Group, HOSTS_BEGIN, HOSTS_END};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use winrust_common::{reg, t, tf};

/// Per-item output reaches the window (or the result file) at once, not in a
/// buffered lump at the end: progress is incremental and never looks frozen.
pub(crate) fn flush_out() {
    let _ = io::stdout().flush();
}

/// Runs a helper with a hard timeout: a hung schtasks/PowerShell is killed
/// and reported as failed for that item instead of freezing the whole run.
/// Stdout is drained on a thread so a chatty helper cannot deadlock on a
/// full pipe while we wait.
pub(crate) fn run_timeout(prog: &str, args: &[&str], secs: u64) -> (bool, String) {
    let mut child = match Command::new(winrust_common::launch::system_program(prog))
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return (false, e.to_string()),
    };
    let mut pipe = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = pipe.read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + Duration::from_secs(secs);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                eprintln!("{}", tf!("ОШИБКА  {prog}: превышено время ожидания ({secs} с), процесс остановлен", "FAILED  {prog}: timed out after {secs} s, process stopped", ja: "失敗  {prog}: {secs} 秒でタイムアウト、プロセスを停止しました", pt: "FALHOU  {prog}: tempo esgotado após {secs} s, processo parado", zh: "失败  {prog}：超时（{secs} 秒），已停止该进程", es: "FALLÓ  {prog}: tiempo agotado tras {secs} s, proceso detenido", de: "FEHLER  {prog}: Zeitüberschreitung nach {secs} s, Prozess gestoppt", fr: "ÉCHEC  {prog} : délai dépassé après {secs} s, processus arrêté", tr: "BAŞARISIZ  {prog}: {secs} sn sonra zaman aşımı, işlem durduruldu", tw: "失敗  {prog}：逾時（{secs} 秒），已停止該處理程序", ko: "실패  {prog}: {secs}초 후 시간 초과, 프로세스 중지됨", uk: "ПОМИЛКА  {prog}: перевищено час очікування ({secs} с), процес зупинено"));
                break None;
            }
            Err(_) => break None,
        }
    };
    let out = reader.join().unwrap_or_default();
    (status.is_some_and(|s| s.success()), String::from_utf8_lossy(&out).into_owned())
}

pub(crate) fn run(prog: &str, args: &[&str]) -> (bool, String) {
    run_timeout(prog, args, 30)
}

pub(crate) fn ps(script: &str) -> (bool, String) {
    ps_timeout(script, 120)
}

pub(crate) fn ps_timeout(script: &str, secs: u64) -> (bool, String) {
    // -ErrorAction does not cover a missing cmdlet: without this the script goes on and exits 0
    let script = format!("$ErrorActionPreference='Stop'; {script}");
    run_timeout("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", &script], secs)
}

/// A PowerShell single-quoted string.
pub(crate) fn psq(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Current start mode as `sc config` spells it. None = service missing, or boot/system driver (never touched).
pub(crate) fn start_mode(svc: &str) -> Option<&'static str> {
    winrust_common::svc::start_mode(svc)
}

#[derive(Debug, PartialEq)]
pub(crate) enum Val {
    Missing,
    Dword(u32),
    Other, // a value of another type: not ours to overwrite
}

/// The value now, read natively; HKCU = the signed-in user's (see `reg::user_path`).
pub(crate) fn reg_val(key: &str, value: &str) -> Val {
    let key = reg::user_path(key);
    match reg::get_dword(&key, value) {
        Some(d) => Val::Dword(d),
        None if reg::exists(&key, Some(value)) => Val::Other,
        None => Val::Missing,
    }
}

pub(crate) fn reg_set(key: &str, value: &str, data: u32) -> bool {
    reg::set_dword(&reg::user_path(key), value, data)
}

/// This process has administrator rights. Without them only per-user (HKCU)
/// items are applied here; system items wait for the one UAC re-run.
pub(crate) fn elevated() -> bool {
    winrust_common::proc::elevated()
}

/// A registry item a standard user owns. Everything else (HKLM policies,
/// services, tasks, hosts, Defender) is a system item.
pub(crate) fn reg_is_user(key: &str) -> bool {
    key.get(..5).is_some_and(|h| h.eq_ignore_ascii_case(r"HKCU\"))
}

/// The per-user undo journal (`%LOCALAPPDATA%\WinRust\debloat\`): only HKCU
/// entries are ever written here, so a standard user can undo their own part.
/// `local_data_dir` follows the signed-in user even in an elevated run.
pub(crate) fn user_undo_path(g: Group) -> Option<PathBuf> {
    winrust_common::install::local_data_dir().map(|d| d.join("debloat").join(g.file()))
}

/// The administrator-protected undo journal (`%ProgramData%\winrust-debloat\`,
/// the path older versions used for everything): system entries live only
/// here, where a standard user cannot plant values for an elevated undo to
/// replay. The folder ACL is hardened in `apply` before anything is written.
pub(crate) fn system_undo_path(g: Group) -> PathBuf {
    PathBuf::from(winrust_common::launch::program_data_dir()).join("winrust-debloat").join(g.file())
}

pub(crate) fn journal_present(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0)
}

pub(crate) fn hosts_path() -> PathBuf {
    PathBuf::from(winrust_common::launch::windows_dir()).join(r"System32\drivers\etc\hosts")
}

/// Task paths (`\Folder\Name`) from `schtasks /query /fo csv /nh`: the first column, quoted.
pub(crate) fn parse_task_names(csv: &str) -> Vec<String> {
    let mut v: Vec<String> = csv.lines().filter_map(|l| l.strip_prefix('"')?.split('"').next().map(str::to_string)).filter(|n| n.starts_with('\\')).collect();
    v.dedup();
    v
}

pub(crate) fn starts_with_any(name: &str, list: &[&str]) -> bool {
    let name = name.to_lowercase();
    list.iter().any(|p| name.starts_with(&p.to_lowercase()))
}

/// The tasks of this Windows whose path starts with an entry of `list`.
pub(crate) fn tasks(list: &[&str]) -> Vec<String> {
    let (_, out) = run("schtasks.exe", &["/query", "/fo", "csv", "/nh"]);
    parse_task_names(&out).into_iter().filter(|n| starts_with_any(n, list)).collect()
}

/// The task's own Enabled flag (inside <Settings>; triggers carry their own flags).
pub(crate) fn task_enabled(name: &str) -> Option<bool> {
    let (ok, xml) = run("schtasks.exe", &["/query", "/tn", name, "/xml"]);
    if !ok {
        return None;
    }
    let settings = xml.split("<Settings>").nth(1)?.split("</Settings>").next()?;
    Some(!settings.contains("<Enabled>false</Enabled>"))
}

pub(crate) fn has_winget() -> bool {
    run_timeout("where.exe", &["winget"], 15).0
}

/// Folders where a build or a game reads thousands of files: caches of cargo, rustup, npm, pip, NuGet, and game libraries.
pub(crate) fn defender_paths() -> Vec<String> {
    let mut v = vec![];
    if let Some(home) = winrust_common::install::user_profile_dir() {
        for d in [".cargo", ".rustup", r".nuget\packages", r".gradle\caches", r".m2\repository"] {
            v.push(home.join(d));
        }
    }
    if let Some(la) = winrust_common::install::local_app_data() {
        v.push(la.join("npm-cache"));
        v.push(la.join(r"pip\cache"));
        v.push(la.join(r"Yarn\Cache"));
        v.push(la.join(r"pnpm\store"));
    }
    v.push(PathBuf::from(winrust_common::launch::program_files_dir()).join("Epic Games"));
    v.extend(steam_libraries());
    // SteamPath is stored with forward slashes and in lower case: one spelling per folder
    let mut seen = std::collections::HashSet::new();
    v.into_iter().filter(|p| p.is_dir()).map(|p| p.display().to_string().replace('/', "\\")).filter(|p| seen.insert(p.to_lowercase())).collect()
}

pub(crate) fn steam_libraries() -> Vec<PathBuf> {
    let Some(root) = reg::get_text(&reg::user_path(r"HKCU\Software\Valve\Steam"), "SteamPath") else { return vec![] };
    let root = root.as_str();
    let vdf = fs::read_to_string(Path::new(root).join(r"steamapps\libraryfolders.vdf")).unwrap_or_default();
    let mut libs = vec![PathBuf::from(root)];
    libs.extend(parse_vdf_paths(&vdf).into_iter().map(PathBuf::from));
    libs.into_iter().map(|l| l.join(r"steamapps\common")).collect()
}

/// `"path"		"D:\\SteamLibrary"` lines of libraryfolders.vdf (backslashes are escaped there).
pub(crate) fn parse_vdf_paths(vdf: &str) -> Vec<String> {
    vdf.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('"').collect();
            (f.len() >= 4 && f[1] == "path").then(|| f[3].replace(r"\\", r"\"))
        })
        .collect()
}

/// Current Defender exclusions (paths and processes), lower case. Err when Defender is not running (another antivirus).
pub(crate) fn defender_exclusions() -> Result<Vec<String>, String> {
    let (ok, out) = ps("$p=Get-MpPreference -ErrorAction Stop; $p.ExclusionPath; $p.ExclusionProcess");
    if !ok {
        return Err(t!("Microsoft Defender здесь не активен (другой антивирус?): исключать нечего", "Microsoft Defender is not active here (another antivirus?): nothing to exclude", ja: "ここでは Microsoft Defender が動作していません (別のウイルス対策ソフト?)。除外するものはありません", pt: "O Microsoft Defender não está ativo aqui (outro antivírus?): nada a excluir", zh: "此处 Microsoft Defender 未启用（装了其他杀毒软件？）：没有可添加的排除项", es: "Microsoft Defender no está activo aquí (¿otro antivirus?): no hay nada que excluir", de: "Microsoft Defender ist hier nicht aktiv (anderes Antivirenprogramm?): nichts auszuschließen", fr: "Microsoft Defender n’est pas actif ici (un autre antivirus ?) : rien à exclure", tr: "Microsoft Defender burada etkin değil (başka antivirüs mü var?): istisna eklenecek bir şey yok", tw: "Microsoft Defender 在此未啟用（是否安裝了其他防毒軟體？）：無項目可排除", uk: "Microsoft Defender тут не активний (інший антивірус?): виключати нічого").into());
    }
    Ok(out.lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect())
}

/// hosts may be in any code page: read and written one char per byte, so nothing of the user's is lost.
pub(crate) fn read_hosts(path: &Path) -> io::Result<String> {
    Ok(fs::read(path)?.into_iter().map(char::from).collect())
}

pub(crate) fn write_hosts(path: &Path, text: &str) -> io::Result<()> {
    let bytes: Vec<u8> = text.chars().map(|c| c as u8).collect();
    // protection tools like to make it read-only: that stays so afterwards
    let Some(was) = fs::metadata(path).ok().map(|m| m.permissions()).filter(|p| p.readonly()) else { return fs::write(path, bytes) };
    let mut open = was.clone();
    #[allow(clippy::permissions_set_readonly_false)] // Windows only: the attribute
    open.set_readonly(false);
    fs::set_permissions(path, open)?;
    let done = fs::write(path, bytes);
    let _ = fs::set_permissions(path, was);
    done
}

pub(crate) fn hosts_block() -> String {
    let mut s = format!("{HOSTS_BEGIN}\r\n");
    for d in BLOCK {
        s += &format!("0.0.0.0 {d}\r\n");
    }
    s + HOSTS_END + "\r\n"
}

/// The hosts text without our block (and without the empty line we put before it).
pub(crate) fn strip_block(text: &str) -> String {
    let (Some(a), Some(b)) = (text.find(HOSTS_BEGIN), text.find(HOSTS_END)) else { return text.to_string() };
    if b < a {
        return text.to_string();
    }
    let mut end = b + HOSTS_END.len();
    let rest = &text[end..];
    end += if rest.starts_with("\r\n") { 2 } else { rest.starts_with('\n') as usize };
    let head = text[..a].trim_end_matches(['\r', '\n']);
    let tail = &text[end..];
    if head.is_empty() { tail.to_string() } else { format!("{head}\r\n{tail}") }
}

