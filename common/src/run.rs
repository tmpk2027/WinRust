//! Running a helper program with a hard time limit, for every program (the installer's
//! own copy is `src/install/bounded.rs`, with its localized message). Plain
//! `Command::status()`/`output()` wait forever: one hung netsh / schtasks / PowerShell
//! froze its caller with no message. Here the child is killed at its limit and the
//! caller gets a `TimedOut` error it can say out loud or fall back from.
//!
//! Only the direct child is killed. A grandchild it started may live on (the Job Object
//! version of this is the arming batch's, not in this tree); callers that must not leave
//! grandchildren behind need that, not this.
use std::{
    io::{self, Read},
    process::{Command, ExitStatus, Output, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

/// How long to wait between looks at the child: often enough that a fast helper is not
/// held up, rarely enough that waiting costs nothing.
const LOOK: Duration = Duration::from_millis(10);

fn timed_out(limit: Duration) -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, format!("did not answer within {} s and was stopped", limit.as_secs()))
}

/// `cmd` waited for, killed after `limit`. Stdio is the caller's to set (null for a
/// GUI program's helpers: inheriting its handles is how starts fail with os error 6).
pub fn status(cmd: &mut Command, limit: Duration) -> io::Result<ExitStatus> {
    let mut child = cmd.spawn()?;
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return Ok(s),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(LOOK),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(timed_out(limit));
            }
            Err(e) => return Err(e),
        }
    }
}

/// `cmd` with captured output, killed after `limit`. The pipes are read on their own
/// threads (a chatty helper prints more than a pipe holds) and are never waited on past
/// a short grace after the child ends: a grandchild holding a pipe open must not hang
/// the caller either. Whatever stdout/stderr the caller set is replaced with pipes.
pub fn output(cmd: &mut Command, limit: Duration) -> io::Result<Output> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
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
    reader(false, child.stderr.take(), tx);
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(LOOK),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(timed_out(limit));
            }
            Err(e) => return Err(e),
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
    Ok(Output { status, stdout, stderr })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;

    fn cmd(args: &[&str]) -> Command {
        let mut c = Command::new(crate::launch::system_program("cmd.exe"));
        c.args(args).creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        c
    }

    #[test]
    fn a_fast_helper_answers_and_a_hung_one_is_stopped() {
        assert!(status(&mut cmd(&["/c", "exit", "7"]), Duration::from_secs(10)).unwrap().code() == Some(7));
        let out = output(&mut cmd(&["/c", "echo", "hi"]), Duration::from_secs(10)).unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("hi"));
        // ping -n 30 would run ~29 s: the limit, not the helper, ends it
        let t = Instant::now();
        let err = status(&mut cmd(&["/c", "ping", "-n", "30", "127.0.0.1"]), Duration::from_millis(300)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert!(t.elapsed() < Duration::from_secs(5), "killed at the limit, not waited out");
    }
}
