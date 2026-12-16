//! Command-line parsing (pure, unit-tested) and console output helpers.

use std::ffi::OsString;
use std::path::PathBuf;

pub const USAGE: &str = "\
FrameStep - free, open-source, frame-accurate video player for research and analysis.
Step frame by frame, flag moments, and capture native-pixel screenshots with annotations
and a time/frame stamp.

USAGE:
    framestep [OPTIONS] [VIDEO_OR_FOLDER]

ARGS:
    VIDEO_OR_FOLDER    A video file to open (its folder is browsed) or a folder to browse.
                       Without it, the last used folder is shown.

OPTIONS:
        --frame <N>    Jump to frame N (0-based) after opening the video
    -h, --help         Print this help and exit
    -V, --version      Print the version and exit
";

#[derive(Debug, PartialEq, Eq)]
pub enum Cli {
    Run { path: Option<PathBuf>, frame: Option<usize> },
    Help,
    Version,
}

pub fn version_line() -> String {
    format!("framestep {}", env!("CARGO_PKG_VERSION"))
}

/// Parse arguments (without the program name). `Err` is a user-facing message.
pub fn parse<I: IntoIterator<Item = OsString>>(args: I) -> Result<Cli, String> {
    let mut path = None;
    let mut frame = None;
    let mut only_positional = false;
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let s = a.to_string_lossy().to_string();
        if only_positional || !s.starts_with('-') || s == "-" {
            if path.is_some() {
                return Err(format!("unexpected extra argument '{s}'"));
            }
            path = Some(PathBuf::from(a));
            continue;
        }
        match s.as_str() {
            "--" => only_positional = true,
            "-h" | "--help" => return Ok(Cli::Help),
            "-V" | "--version" => return Ok(Cli::Version),
            "--frame" => {
                let v = it.next().ok_or("--frame needs a number")?;
                frame = Some(v.to_string_lossy().parse::<usize>().map_err(|_| format!("invalid frame number '{}'", v.to_string_lossy()))?);
            }
            _ if s.starts_with("--frame=") => {
                let v = &s["--frame=".len()..];
                frame = Some(v.parse::<usize>().map_err(|_| format!("invalid frame number '{v}'"))?);
            }
            _ => return Err(format!("unknown option '{s}'")),
        }
    }
    Ok(Cli::Run { path, frame })
}

/// Print to stdout/stderr. The Windows build is a GUI-subsystem program with no console of its
/// own, so attach to the parent console (cmd/PowerShell) and write to it directly.
pub fn print(text: &str, to_stderr: bool) {
    #[cfg(windows)]
    {
        if write_to_parent_console(text) {
            return;
        }
    }
    if to_stderr {
        eprint!("{text}");
    } else {
        print!("{text}");
    }
}

#[cfg(windows)]
fn write_to_parent_console(text: &str) -> bool {
    use std::io::Write;
    extern "system" {
        fn AttachConsole(pid: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    // SAFETY: plain Win32 call; failure (no parent console) just returns 0.
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } == 0 {
        return false;
    }
    match std::fs::OpenOptions::new().write(true).open("CONOUT$") {
        Ok(mut f) => f.write_all(text.as_bytes()).is_ok(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(a: &[&str]) -> Result<Cli, String> {
        parse(a.iter().map(OsString::from))
    }

    #[test]
    fn no_args_and_paths() {
        assert_eq!(p(&[]), Ok(Cli::Run { path: None, frame: None }));
        assert_eq!(p(&["a.mp4"]), Ok(Cli::Run { path: Some("a.mp4".into()), frame: None }));
        assert_eq!(p(&["/some dir/with space"]), Ok(Cli::Run { path: Some("/some dir/with space".into()), frame: None }));
        assert_eq!(p(&["-"]), Ok(Cli::Run { path: Some("-".into()), frame: None }));
    }

    #[test]
    fn help_and_version_win() {
        assert_eq!(p(&["--help"]), Ok(Cli::Help));
        assert_eq!(p(&["-h"]), Ok(Cli::Help));
        assert_eq!(p(&["-V"]), Ok(Cli::Version));
        assert_eq!(p(&["--version"]), Ok(Cli::Version));
        assert_eq!(p(&["a.mp4", "--help"]), Ok(Cli::Help));
    }

    #[test]
    fn frame_option() {
        assert_eq!(p(&["--frame", "100", "a.mp4"]), Ok(Cli::Run { path: Some("a.mp4".into()), frame: Some(100) }));
        assert_eq!(p(&["a.mp4", "--frame=7"]), Ok(Cli::Run { path: Some("a.mp4".into()), frame: Some(7) }));
        assert!(p(&["--frame"]).is_err());
        assert!(p(&["--frame", "abc"]).is_err());
        assert!(p(&["--frame", "-3"]).is_err());
    }

    #[test]
    fn unknown_options_and_extra_args_are_errors() {
        assert_eq!(p(&["--bogus"]), Err("unknown option '--bogus'".into()));
        assert!(p(&["-x"]).is_err());
        assert!(p(&["a.mp4", "b.mp4"]).is_err());
    }

    #[test]
    fn double_dash_allows_dash_names() {
        assert_eq!(p(&["--", "--weird.mp4"]), Ok(Cli::Run { path: Some("--weird.mp4".into()), frame: None }));
    }

    #[test]
    fn version_text() {
        assert_eq!(version_line(), format!("framestep {}", env!("CARGO_PKG_VERSION")));
        assert!(USAGE.contains("VIDEO_OR_FOLDER") && USAGE.contains("--version"));
    }
}
