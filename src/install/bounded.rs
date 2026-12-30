//! Running a helper program with a hard time limit. Plain `Command::output()` waits
//! forever: one hung reg.exe / taskkill / PowerShell / component `--install` (an
//! antivirus holding it, a stuck service) froze the whole install past 20 minutes
//! with no message and no way out. Every helper the installer runs goes through
//! here, is killed at its limit, and the failure says plainly what timed out.
use std::{
    io::Read,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};
use winrust_common::tf;

/// Seconds a helper may run before it is killed. Component self-installs get the
/// longest leash; registry and process tools answer in well under a second on a
/// healthy PC, so a long silence there is a hang, not work.
pub(crate) fn limit_for(prog: &str, args: &[&str]) -> u64 {
    let base = prog.rsplit(['\\', '/']).next().unwrap_or(prog).to_lowercase();
    // A limit that is too tight is its own regression: on a slow or antivirus-scanned
    // PC the same helper that answered in a second here needs minutes there, and
    // killing it turned a slow-but-working install into a failed one. Generous
    // limits still bound a real hang, and every caller treats a timeout as one
    // step's failure, never as a reason to abandon the rest.
    if args.iter().any(|a| matches!(*a, "--install" | "--uninstall" | "--apply" | "--undo" | "--undo-speed")) {
        300 // component self-install / apply: tasks, services, app removal
    } else if base.starts_with("powershell") || base.starts_with("pwsh") {
        120 // first PowerShell start under an antivirus is slow
    } else if base.starts_with("takeown") || base.starts_with("icacls") {
        180 // recursive over a component folder
    } else if base.starts_with("reg") || base.starts_with("taskkill") || base.starts_with("sc.") {
        60 // a stuck service stop / registry import on a busy PC
    } else {
        90 // --restore, --autostart and the rest
    }
}

/// `prog args` with captured output, killed after `secs`. The pipes are read on
/// their own threads (a recursive takeown prints more than a pipe holds) and are
/// never waited on past a short grace after the child ends: a grandchild holding
/// the pipe open must not hang the install either.
#[allow(dead_code)] // the standalone test target exercises only limit_for/decode
pub(crate) fn out_bounded(prog: &str, args: &[String], secs: u64) -> Result<String, String> {
    let mut child = Command::new(winrust_common::launch::system_program(prog))
        .args(args)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{prog}: {e}"))?;
    let (tx, rx) = mpsc::channel::<(bool, Vec<u8>)>();
    fn reader(is_out: bool, pipe: Option<impl Read + Send + 'static>, tx: mpsc::Sender<(bool, Vec<u8>)>) {
        if let Some(mut pipe) = pipe {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = pipe.read_to_end(&mut buf);
                let _ = tx.send((is_out, buf));
            });
        }
    }
    reader(true, child.stdout.take(), tx.clone());
    reader(false, child.stderr.take(), tx.clone());
    drop(tx);
    let deadline = Instant::now() + Duration::from_secs(secs);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            Err(e) => return Err(format!("{prog}: {e}")),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(tf!("{prog} не ответил за {secs} с и был остановлен: похоже, его держит антивирус или зависшая служба Windows. Разрешите WinRust в антивирусе, перезагрузите компьютер и попробуйте снова",
                    "{prog} did not answer within {secs} s and was stopped: an antivirus or a stuck Windows service is likely holding it. Allow WinRust in your antivirus, restart the PC and try again",
                    zh: "{prog} 超过 {secs} 秒没反应，已被停掉：多半是杀毒软件或卡住的 Windows 服务拦住了它。请在杀毒软件里放行 WinRust、重启电脑后再试",
                    tw: "{prog} 超過 {secs} 秒沒反應，已被停掉：多半是防毒軟體或卡住的 Windows 服務攔住了它。請在防毒軟體裡放行 WinRust、重新啟動電腦後再試"));
            }
        }
    };
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let grace = Instant::now() + Duration::from_secs(3);
    for _ in 0..2 {
        match rx.recv_timeout(grace.saturating_duration_since(Instant::now())) {
            Ok((true, buf)) => stdout = buf,
            Ok((false, buf)) => stderr = buf,
            Err(_) => break, // a grandchild still holds a pipe; what we have is enough
        }
    }
    if status.success() {
        Ok(decode(&stdout))
    } else {
        Err(format!("{prog} {}: {}{}", args.join(" "), decode(&stdout).trim(), decode(&stderr).trim()))
    }
}

/// Helper output as text. reg.exe / sc.exe / taskkill print in the OEM code page
/// (936 on a Chinese Windows), so a plain UTF-8 lossy decode turned "拒绝访问"
/// into noise and the access-denied fallbacks never recognised it there.
fn decode(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    #[link(name = "kernel32")]
    unsafe extern "system" { fn MultiByteToWideChar(cp: u32, flags: u32, src: *const u8, len: i32, dst: *mut u16, cap: i32) -> i32; }
    let mut wide = vec![0u16; bytes.len()];
    let n = unsafe { MultiByteToWideChar(1, 0, bytes.as_ptr(), bytes.len() as i32, wide.as_mut_ptr(), wide.len() as i32) }; // CP_OEMCP
    if n > 0 {
        String::from_utf16_lossy(&wide[..n as usize])
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_helpers_get_a_long_leash() {
        assert!(limit_for("rs.exe", &["--install"]) >= 300);
        assert!(limit_for("debloat.exe", &["--apply"]) >= 300);
        assert!(limit_for("debloat.exe", &["--undo"]) >= 300);
        assert!(limit_for("powershell", &["-Command", "x"]) >= 120);
        assert!(limit_for(r"C:\Windows\System32\reg.exe", &["add", r"HKLM\X"]) >= 60);
        assert!(limit_for("topbar.exe", &["--restore"]) >= 90);
    }

    #[test]
    fn utf8_output_is_kept_as_is() {
        assert_eq!(decode("拒绝访问".as_bytes()), "拒绝访问");
        assert_eq!(decode(b"plain"), "plain");
    }
}
