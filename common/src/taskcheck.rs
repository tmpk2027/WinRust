//! Checking a scheduled task before running it blind. The guardians start the bar
//! through its logon task (`schtasks /run /tn topbar`): whoever can replace that task
//! (another program, a leftover from another install) would get their program started
//! by us, with the task's principal and run level. So the task's XML is read first and
//! only run when it is the task the installer made: our exe, no arguments, the signed-in
//! user interactively, least privilege. Anything else: the caller starts the exe itself.

/// What the installer writes for a user's logon task (see `src/task.rs`): the exe path,
/// no arguments, `<UserId>` of the user with `InteractiveToken`, `LeastPrivilege`.
/// `xml` is `schtasks /query /tn <name> /xml` output; `exe` is the path it must name.
/// Comparison ignores case and `/` vs `\` (Windows paths), and XML entity escapes.
pub fn task_is_ours(xml: &str, exe: &str) -> bool {
    let Some(command) = tag(xml, "Command") else { return false };
    if norm(&unescape(&command)) != norm(exe) {
        return false;
    }
    // arguments: absent, or empty — anything else is not the task we made
    if tag(xml, "Arguments").is_some_and(|a| !unescape(&a).trim().is_empty()) {
        return false;
    }
    if tag(xml, "RunLevel").is_none_or(|r| r.trim() != "LeastPrivilege") {
        return false;
    }
    // the principal: the signed-in user interactively, never SYSTEM or a service account
    let Some(principal) = section(xml, "Principals") else { return false };
    let user = tag(&principal, "UserId").unwrap_or_default();
    let user = unescape(&user);
    let user = user.trim();
    if user.is_empty() || user.eq_ignore_ascii_case("S-1-5-18") || user.eq_ignore_ascii_case("SYSTEM") {
        return false;
    }
    tag(&principal, "LogonType").is_some_and(|t| t.trim() == "InteractiveToken")
}

/// `schtasks /query /xml` output as text: it declares UTF-16 and writes UTF-16LE
/// when redirected, but a console code page can make it plain bytes instead. Both
/// are read; anything else simply will not verify as ours.
pub fn decode_xml(bytes: &[u8]) -> String {
    let utf16 = bytes.starts_with(&[0xFF, 0xFE]) || (bytes.len() > 3 && bytes[0] == b'<' && bytes[1] == 0);
    if utf16 {
        let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units).trim_start_matches('\u{feff}').to_string()
    } else {
        String::from_utf8_lossy(bytes).trim_start_matches('\u{feff}').to_string()
    }
}

fn norm(path: &str) -> String {
    path.trim().trim_matches('"').replace('/', "\\").to_lowercase()
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// The text of the first `<name>...</name>` (attributes on the opening tag allowed).
fn tag(xml: &str, name: &str) -> Option<String> {
    let open = format!("<{name}");
    let at = xml.find(&open)?;
    let rest = &xml[at + open.len()..];
    let rest = rest.strip_prefix('>').or_else(|| rest.split_once('>').map(|(_, r)| r))?;
    let end = rest.find(&format!("</{name}>"))?;
    Some(rest[..end].to_string())
}

/// The inside of the first `<name>...</name>` section.
fn section(xml: &str, name: &str) -> Option<String> {
    tag(xml, name)
}

#[cfg(test)]
mod tests {
    use super::{decode_xml, task_is_ours};

    const EXE: &str = r"C:\Program Files\topbar\topbar.exe";

    fn xml(command: &str, args: &str, level: &str, user: &str, logon: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?><Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task"><Triggers><LogonTrigger><Enabled>true</Enabled><Delay>PT0S</Delay><UserId>{user}</UserId></LogonTrigger></Triggers><Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>{logon}</LogonType><RunLevel>{level}</RunLevel></Principal></Principals><Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy></Settings><Actions Context="Author"><Exec><Command>{command}</Command>{args}</Exec></Actions></Task>"#
        )
    }

    fn ours() -> String {
        xml(EXE, "", "LeastPrivilege", "S-1-5-21-1-2-3-1001", "InteractiveToken")
    }

    #[test]
    fn the_installers_own_task_is_run() {
        assert!(task_is_ours(&ours(), EXE));
        assert!(task_is_ours(&ours(), &EXE.to_lowercase()), "paths compare without case");
        assert!(task_is_ours(&xml(EXE, "<Arguments></Arguments>", "LeastPrivilege", "DESKTOP\\user", "InteractiveToken"), EXE));
    }

    #[test]
    fn schtasks_xml_is_read_in_either_encoding() {
        assert_eq!(decode_xml(b"<Task/>"), "<Task/>");
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("<Task/>".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(decode_xml(&utf16), "<Task/>");
        let bare: Vec<u8> = "<Task/>".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(decode_xml(&bare), "<Task/>");
    }

    #[test]
    fn a_replaced_task_is_not_run() {
        // another program in our task's name
        assert!(!task_is_ours(&xml(r"C:\Users\Public\evil.exe", "", "LeastPrivilege", "S-1-5-21-1-2-3-1001", "InteractiveToken"), EXE));
        // our exe, but with arguments we never gave it
        assert!(!task_is_ours(&xml(EXE, "<Arguments>--restore</Arguments>", "LeastPrivilege", "S-1-5-21-1-2-3-1001", "InteractiveToken"), EXE));
        // elevated, or SYSTEM: not the least-privilege user task the installer made
        assert!(!task_is_ours(&xml(EXE, "", "HighestAvailable", "S-1-5-21-1-2-3-1001", "InteractiveToken"), EXE));
        assert!(!task_is_ours(&xml(EXE, "", "LeastPrivilege", "S-1-5-18", "InteractiveToken"), EXE));
        assert!(!task_is_ours(&xml(EXE, "", "LeastPrivilege", "S-1-5-21-1-2-3-1001", "Password"), EXE));
        assert!(!task_is_ours("", EXE));
        assert!(!task_is_ours("<Task></Task>", EXE));
    }
}
