//! winget backend: search / install / uninstall / upgrade / list, and the table parser.
//! Installs are real packages from the winget community source; exit codes are checked.
use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone)]
pub struct App {
    pub name: String,
    pub id: String,
    pub version: String,
}

pub fn winget(args: &[&str]) -> Result<String, String> {
    let alias = std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join(r"Microsoft\WindowsApps\winget.exe")).filter(|p| p.exists()); // a WindowsApps execution alias, not in System32
    let out = Command::new(alias.as_deref().map_or(std::ffi::OsStr::new("winget"), |p| p.as_os_str()))
        .args(args)
        .args(["--disable-interactivity", "--accept-source-agreements"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("winget not available: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let detail = if err.is_empty() { text.trim().to_string() } else { err };
        return Err(if detail.is_empty() { format!("winget exited with {}", out.status) } else { detail });
    }
    Ok(text)
}

/// winget search prints a fixed-width table: Name  Id  Version  Match  Source.
/// The Id column start is taken from the header line.
pub fn parse_search(text: &str) -> Vec<App> {
    let mut apps = Vec::new();
    let mut id_col = None;
    for line in text.lines() {
        if id_col.is_none() {
            if let Some(pos) = line.find("Id") {
                if line.contains("Name") && line.contains("Version") {
                    id_col = Some(pos);
                }
            }
            continue;
        }
        let col = id_col.unwrap();
        let chars: Vec<char> = line.chars().collect();
        if chars.len() <= col {
            continue;
        }
        let name: String = chars[..col].iter().collect::<String>().trim().to_string();
        let rest: String = chars[col..].iter().collect();
        let mut parts = rest.split_whitespace();
        let (Some(id), version) = (parts.next(), parts.next().unwrap_or("")) else {
            continue;
        };
        if name.is_empty() || id.chars().all(|c| c == '-') || !id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '{' | '}')) {
            continue;
        }
        apps.push(App { name, id: id.to_string(), version: version.to_string() });
    }
    apps
}

pub fn search(query: &str) -> Result<Vec<App>, String> {
    Ok(parse_search(&winget(&["search", "--query", query, "--count", "60"])?))
}

pub fn install(id: &str) -> Result<String, String> {
    if id.trim().is_empty() { return Err("no app selected".into()); }
    winget(&["install", "--id", id, "-e", "--accept-package-agreements"])
}


pub fn uninstall(id: &str) -> Result<String, String> {
    if id.trim().is_empty() { return Err("no app selected".into()); }
    winget(&["uninstall", "--id", id, "-e"])
}

pub fn upgrade_all() -> Result<String, String> {
    winget(&["upgrade", "--all", "--accept-package-agreements"])
}

#[cfg(test)]
mod tests {
    use super::parse_search;

    #[test]
    fn parses_search_and_list_tables() {
        let text = "Name          Id            Version  Source\n---------------------------------------------\nGit           Git.Git       2.47.0   winget\nSome App      ARP\\Machine   1.0\n";
        let apps = parse_search(text);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].id, "Git.Git");
        assert_eq!(apps[0].version, "2.47.0");
    }
}
