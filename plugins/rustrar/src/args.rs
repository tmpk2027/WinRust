//! What the command line asked for. Pure parsing: the binary only executes the result,
//! and the right-click verbs the installer registers are exactly these spellings.
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// No archive named: the window with the format boundary and how to use it.
    Window,
    /// `rustrar <archive>`: the window listing that archive (double-click, "Open with").
    Open(PathBuf),
    List(PathBuf),
    /// Extract into the archive's own folder.
    ExtractHere(PathBuf),
    /// Extract into a new folder named after the archive, beside it.
    ExtractToFolder(PathBuf),
    Extract(PathBuf, PathBuf),
    /// Pack into a named destination: `rustrar --pack out.zip in1 in2…`
    Pack(PathBuf, Vec<PathBuf>),
    /// Right-click compress: one input, a free sibling name with this ending (`zip`/`7z`).
    CompressSibling(&'static str, PathBuf),
    Help,
}

pub const USAGE: &str = "\
rustrar — archive manager (create ZIP/7z/TAR/TAR.GZ; extract ZIP/7z/RAR/TAR/TAR.GZ/TAR.BZ2/TAR.XZ/TAR.ZST; RAR is extract-only)

  rustrar <archive>                      open the window listing the archive
  rustrar --list <archive>               list what is inside
  rustrar --extract-here <archive>       extract beside the archive
  rustrar --extract-to-folder <archive>  extract into a new folder named after it
  rustrar --extract <archive> <folder>   extract into a folder
  rustrar --pack <out.zip|.7z|.tar|.tar.gz> <input>...
  rustrar --compress-zip <input>         pack beside the input (right-click verb)
  rustrar --compress-7z <input>
";

pub fn parse(args: &[String]) -> Result<Action, String> {
    let one = |rest: &[String], what: &str| -> Result<PathBuf, String> {
        match rest {
            [only] => Ok(PathBuf::from(only)),
            _ => Err(format!("{what} takes exactly one path\n\n{USAGE}")),
        }
    };
    match args.split_first() {
        None => Ok(Action::Window),
        Some((flag, rest)) => match flag.as_str() {
            "--help" | "-h" | "/?" => Ok(Action::Help),
            "--list" => Ok(Action::List(one(rest, "--list")?)),
            "--extract-here" => Ok(Action::ExtractHere(one(rest, "--extract-here")?)),
            "--extract-to-folder" => Ok(Action::ExtractToFolder(one(rest, "--extract-to-folder")?)),
            "--compress-zip" => Ok(Action::CompressSibling("zip", one(rest, "--compress-zip")?)),
            "--compress-7z" => Ok(Action::CompressSibling("7z", one(rest, "--compress-7z")?)),
            "--extract" => match rest {
                [archive, folder] => Ok(Action::Extract(PathBuf::from(archive), PathBuf::from(folder))),
                _ => Err(format!("--extract takes an archive and a folder\n\n{USAGE}")),
            },
            "--pack" => match rest.split_first() {
                Some((dest, inputs)) if !inputs.is_empty() => {
                    Ok(Action::Pack(PathBuf::from(dest), inputs.iter().map(PathBuf::from).collect()))
                }
                _ => Err(format!("--pack takes a destination and at least one input\n\n{USAGE}")),
            },
            flag if flag.starts_with('-') => Err(format!("unknown option {flag}\n\n{USAGE}")),
            _ => Ok(Action::Open(one(args, "opening an archive")?)),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Result<Action, String> {
        parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn the_verbs_and_the_double_click_parse() {
        assert_eq!(parse_strs(&[]).unwrap(), Action::Window);
        assert_eq!(parse_strs(&["a.zip"]).unwrap(), Action::Open("a.zip".into()));
        assert_eq!(parse_strs(&["--extract-here", "a.rar"]).unwrap(), Action::ExtractHere("a.rar".into()));
        assert_eq!(parse_strs(&["--extract-to-folder", "a.7z"]).unwrap(), Action::ExtractToFolder("a.7z".into()));
        assert_eq!(parse_strs(&["--compress-zip", "dir"]).unwrap(), Action::CompressSibling("zip", "dir".into()));
        assert_eq!(
            parse_strs(&["--pack", "out.tar.gz", "a", "b"]).unwrap(),
            Action::Pack("out.tar.gz".into(), vec!["a".into(), "b".into()]));
    }

    #[test]
    fn wrong_shapes_are_refused_with_the_usage() {
        for args in [&["--list"][..], &["--extract", "a.zip"][..], &["--pack", "out.zip"][..], &["--nope", "x"][..], &["a.zip", "b.zip"][..]] {
            assert!(parse_strs(args).is_err(), "{args:?}");
        }
    }
}
