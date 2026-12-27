//! Action flows and their file: `%APPDATA%\WinRust\flows.txt`, one flow after another —
//! `flow: <name>` then `step: <kind> <value>` lines. Values escape `\`, newline and tab, so any text fits a line.
//! Parsing is tolerant: unknown lines and steps are skipped, a broken file still yields the flows that read well.
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Open, // a program or file, optionally `path | arguments`
    Wait, // milliseconds
    Type, // text typed into the foreground window
    Keys, // a combination like ctrl+shift+s
    Url,  // a web address
    Copy, // text put on the clipboard
}

impl Kind {
    pub(super) const ALL: [Kind; 6] = [Kind::Open, Kind::Wait, Kind::Type, Kind::Keys, Kind::Url, Kind::Copy];

    fn key(self) -> &'static str {
        match self {
            Kind::Open => "open",
            Kind::Wait => "wait",
            Kind::Type => "type",
            Kind::Keys => "keys",
            Kind::Url => "url",
            Kind::Copy => "copy",
        }
    }

    fn from_key(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.key() == s)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Step {
    pub(super) kind: Kind,
    pub(super) value: String,
}

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Flow {
    pub(super) name: String,
    pub(super) steps: Vec<Step>,
}

/// The example a first run starts with: open Notepad and type a line into it.
pub(super) fn sample(name: &str, typed: &str) -> Flow {
    let step = |kind, value: &str| Step { kind, value: value.into() };
    Flow { name: name.into(), steps: vec![step(Kind::Open, "notepad.exe"), step(Kind::Wait, "800"), step(Kind::Type, typed)] }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

fn serialize(flows: &[Flow]) -> String {
    let mut out = String::from("# WinRust flows: flow: <name>, then step: <open|wait|type|keys|url|copy> <value>\n");
    for flow in flows {
        out.push_str(&format!("flow: {}\n", escape(&flow.name)));
        for step in &flow.steps {
            out.push_str(&format!("step: {} {}\n", step.kind.key(), escape(&step.value)));
        }
    }
    out
}

fn parse(text: &str) -> Vec<Flow> {
    let mut flows: Vec<Flow> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix("flow:") {
            flows.push(Flow { name: unescape(name.trim()), steps: Vec::new() });
        } else if let Some(rest) = line.strip_prefix("step:") {
            let Some(flow) = flows.last_mut() else { continue };
            let (key, value) = rest.trim().split_once(char::is_whitespace).unwrap_or((rest.trim(), ""));
            if let Some(kind) = Kind::from_key(key) {
                flow.steps.push(Step { kind, value: unescape(value.trim()) });
            }
        }
    }
    flows
}

fn file() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(r"WinRust\flows.txt"))
}

/// The saved flows; None when there is no file yet (the window then starts from the example).
pub(super) fn load() -> Option<Vec<Flow>> {
    let text = std::fs::read_to_string(file()?).ok()?;
    let flows = parse(&text);
    (!flows.is_empty()).then_some(flows)
}

pub(super) fn save(flows: &[Flow]) -> std::io::Result<()> {
    let path = file().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "APPDATA"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serialize(flows))
}

/// A key combination like `ctrl+shift+s` as virtual-key codes, in press order; None when a name is unknown.
pub(super) fn parse_keys(s: &str) -> Option<Vec<u16>> {
    let mut out = Vec::new();
    for part in s.split('+') {
        let part = part.trim().to_ascii_lowercase();
        let vk = match part.as_str() {
            "ctrl" | "control" => 0x11,
            "alt" => 0x12,
            "shift" => 0x10,
            "win" => 0x5b,
            "enter" | "return" => 0x0d,
            "esc" | "escape" => 0x1b,
            "tab" => 0x09,
            "space" => 0x20,
            "backspace" | "back" => 0x08,
            "delete" | "del" => 0x2e,
            "insert" | "ins" => 0x2d,
            "home" => 0x24,
            "end" => 0x23,
            "pageup" | "pgup" => 0x21,
            "pagedown" | "pgdn" => 0x22,
            "left" => 0x25,
            "up" => 0x26,
            "right" => 0x27,
            "down" => 0x28,
            ";" => 0xba,
            "=" => 0xbb,
            "," => 0xbc,
            "-" => 0xbd,
            "." => 0xbe,
            "/" => 0xbf,
            "`" => 0xc0,
            "[" => 0xdb,
            "\\" => 0xdc,
            "]" => 0xdd,
            "'" => 0xde,
            _ => {
                if let Some(n) = part.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()).filter(|n| (1..=12).contains(n)) {
                    0x70 + n - 1 // F1..F12
                } else if part.len() == 1 && part.as_bytes()[0].is_ascii_alphanumeric() {
                    part.as_bytes()[0].to_ascii_uppercase() as u16
                } else {
                    return None;
                }
            }
        };
        out.push(vk);
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::{Flow, Kind, Step, parse, parse_keys, sample, serialize};

    #[test]
    fn flows_round_trip_through_the_file_format() {
        let flows = vec![
            sample("示例", "你好\n第二行\t带\\反斜杠"),
            Flow { name: "empty".into(), steps: vec![] },
            Flow { name: "keys".into(), steps: vec![Step { kind: Kind::Keys, value: "ctrl+shift+s".into() }] },
        ];
        assert_eq!(parse(&serialize(&flows)), flows);
    }

    #[test]
    fn a_broken_file_still_yields_what_reads_well() {
        let text = "# comment\nstep: open orphan.exe\nflow: one\nstep: bogus x\nstep: wait 500\nnonsense\nflow: two\nstep: url https://example.com\n";
        let flows = parse(text);
        assert_eq!(flows.len(), 2);
        assert_eq!(flows[0].steps, [Step { kind: Kind::Wait, value: "500".into() }]);
        assert_eq!(flows[1].steps[0].kind, Kind::Url);
        assert!(parse("").is_empty());
    }

    #[test]
    fn key_combinations_parse_or_fail_whole() {
        assert_eq!(parse_keys("ctrl+shift+s"), Some(vec![0x11, 0x10, b'S' as u16]));
        assert_eq!(parse_keys("Alt + F4"), Some(vec![0x12, 0x73]));
        assert_eq!(parse_keys("win+e"), Some(vec![0x5b, b'E' as u16]));
        assert_eq!(parse_keys("ctrl+banana"), None);
        assert_eq!(parse_keys(""), None);
        assert_eq!(parse_keys("ctrl+"), None);
    }
}
