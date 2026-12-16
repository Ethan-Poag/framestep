//! Output-path guard: nothing the dewarp writes may ever overwrite or alias the source video
//! (or any other existing file). Outputs are created with `create_new`, so an existing file at
//! the target - the source included - can never be truncated; the name is made unique instead.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

/// Marker every processed video copy carries in its file name.
pub const MARKER: &str = "dewarp-experimental";

/// `<video stem>.dewarp-experimental.<ext>`
pub fn processed_video_name(video: &Path, ext: &str) -> String {
    let stem = video.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "video".into());
    format!("{stem}.{MARKER}.{}", ext.trim_start_matches('.'))
}

#[derive(Debug)]
pub enum GuardError {
    SourceMissing(String),
    Io(String),
}

impl std::fmt::Display for GuardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GuardError::SourceMissing(s) => write!(f, "source video not found: {s}"),
            GuardError::Io(s) => write!(f, "{s}"),
        }
    }
}

fn norm(p: &Path) -> String {
    crate::clean_canonical(p).to_string_lossy().to_lowercase().replace('\\', "/")
}

/// Do two paths designate the same file? Conservative: canonical spelling equal (symlinks,
/// `..`, relative paths, Windows verbatim prefixes resolved), equal ignoring case (Windows/macOS
/// are case-insensitive; treating case variants as the same file elsewhere is only ever safe),
/// or - on Unix - the same device and inode (hard links).
pub fn same_file(a: &Path, b: &Path) -> bool {
    if norm(a) == norm(b) {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(x), Ok(y)) = (std::fs::metadata(a), std::fs::metadata(b)) {
            if x.dev() == y.dev() && x.ino() == y.ino() {
                return true;
            }
        }
    }
    false
}

fn exists_at_all(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok() // also catches dangling symlinks
}

fn numbered(name: &str, n: u32) -> String {
    if n <= 1 {
        return name.to_string();
    }
    // insert "-n" before the final extension: a.dewarp-experimental.mp4 -> a.dewarp-experimental-2.mp4
    match name.rsplit_once('.') {
        Some((stem, ext)) => format!("{stem}-{n}.{ext}"),
        None => format!("{name}-{n}"),
    }
}

/// Reserve a brand-new output file next to/under `desired`'s folder. The returned path is
/// guaranteed not to be (a spelling of) `source` and not to have existed; an empty file has been
/// created there (and is the caller's to fill or delete). If `desired` is taken, `-2`, `-3`, ...
/// is appended to the name.
pub fn reserve_output(source: &Path, desired: &Path) -> Result<(PathBuf, File), GuardError> {
    if !source.exists() {
        return Err(GuardError::SourceMissing(source.display().to_string()));
    }
    let parent = match desired.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    std::fs::create_dir_all(&parent).map_err(|e| GuardError::Io(format!("cannot create {}: {e}", parent.display())))?;
    let parent = crate::clean_canonical(&parent);
    let name = desired.file_name().ok_or_else(|| GuardError::Io("output has no file name".into()))?.to_string_lossy().into_owned();
    for n in 1..10_000u32 {
        let cand = parent.join(numbered(&name, n));
        if same_file(&cand, source) || exists_at_all(&cand) {
            continue;
        }
        match OpenOptions::new().write(true).create_new(true).open(&cand) {
            Ok(f) => {
                // paranoia: whatever we just created must not alias the source
                if same_file(&cand, source) {
                    drop(f);
                    let _ = std::fs::remove_file(&cand);
                    continue;
                }
                return Ok((cand, f));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(GuardError::Io(format!("cannot create {}: {e}", cand.display()))),
        }
    }
    Err(GuardError::Io("no free output name".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fs-guard-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn src_in(d: &Path, name: &str) -> PathBuf {
        let p = d.join(name);
        std::fs::write(&p, b"ORIGINAL VIDEO BYTES").unwrap();
        p
    }

    fn untouched(p: &Path) -> bool {
        std::fs::read(p).map(|b| b == b"ORIGINAL VIDEO BYTES").unwrap_or(false)
    }

    #[test]
    fn name_has_marker() {
        assert_eq!(processed_video_name(Path::new("/a/b/whale.mp4"), "mkv"), "whale.dewarp-experimental.mkv");
        assert_eq!(processed_video_name(Path::new("x.tar.mp4"), ".mp4"), "x.tar.dewarp-experimental.mp4");
    }

    #[test]
    fn plain_output_is_created_and_distinct() {
        let d = tmp("plain");
        let s = src_in(&d, "v.mp4");
        let (out, _f) = reserve_output(&s, &d.join("exports/v.dewarp-experimental.mp4")).unwrap();
        assert!(out.exists() && !same_file(&out, &s));
        assert!(out.to_string_lossy().ends_with("v.dewarp-experimental.mp4"));
        assert!(untouched(&s));
    }

    #[test]
    fn output_equal_to_source_is_refused_and_renamed() {
        let d = tmp("equal");
        let s = src_in(&d, "v.mp4");
        let (out, _f) = reserve_output(&s, &s).unwrap();
        assert!(!same_file(&out, &s));
        assert_ne!(out, crate::clean_canonical(&s));
        assert!(untouched(&s), "source bytes unchanged");
        assert_eq!(out.file_name().unwrap().to_string_lossy(), "v-2.mp4");
    }

    #[test]
    fn different_spellings_of_the_source_are_caught() {
        let d = tmp("spell");
        std::fs::create_dir_all(d.join("sub")).unwrap();
        let s = src_in(&d, "v.mp4");
        for spelled in [d.join("sub/../v.mp4"), d.join("./v.mp4"), PathBuf::from(format!("{}//v.mp4", d.display()))] {
            assert!(same_file(&spelled, &s), "{}", spelled.display());
            let (out, _f) = reserve_output(&s, &spelled).unwrap();
            assert!(!same_file(&out, &s));
            assert!(untouched(&s));
        }
    }

    #[test]
    fn case_variants_are_treated_as_the_same_file() {
        let d = tmp("case");
        let s = src_in(&d, "Whale.MP4");
        // on a case-insensitive file system (Windows/macOS) this *is* the source; on Linux it is a
        // different file, but the guard stays conservative and never writes to it either way
        assert!(same_file(&d.join("whale.mp4"), &s));
        let (out, _f) = reserve_output(&s, &d.join("whale.mp4")).unwrap();
        assert!(!same_file(&out, &s));
        assert!(untouched(&s));
        assert!(norm(&out) != norm(&s));
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_and_hard_links_to_the_source_are_caught() {
        let d = tmp("links");
        let s = src_in(&d, "v.mp4");
        let sym = d.join("link.mp4");
        std::os::unix::fs::symlink(&s, &sym).unwrap();
        assert!(same_file(&sym, &s));
        let (out, _f) = reserve_output(&s, &sym).unwrap();
        assert!(!same_file(&out, &s) && !same_file(&out, &sym));
        assert!(untouched(&s));
        let hard = d.join("hard.mp4");
        std::fs::hard_link(&s, &hard).unwrap();
        assert!(same_file(&hard, &s), "same inode");
        let (out2, _f2) = reserve_output(&s, &hard).unwrap();
        assert!(!same_file(&out2, &s));
        assert!(untouched(&s) && untouched(&hard));
        // symlinked directory containing the source
        let dir_link = d.join("dirlink");
        std::os::unix::fs::symlink(&d, &dir_link).unwrap();
        assert!(same_file(&dir_link.join("v.mp4"), &s));
        let (out3, _f3) = reserve_output(&s, &dir_link.join("v.mp4")).unwrap();
        assert!(!same_file(&out3, &s));
        assert!(untouched(&s));
        // dangling symlink at the target is "something exists there": never written through
        let dangling = d.join("dangling.mkv");
        std::os::unix::fs::symlink(d.join("does-not-exist"), &dangling).unwrap();
        let (out4, _f4) = reserve_output(&s, &dangling).unwrap();
        assert_ne!(out4.file_name(), dangling.file_name());
        assert!(!d.join("does-not-exist").exists());
    }

    #[test]
    fn existing_file_at_output_is_never_overwritten() {
        let d = tmp("exists");
        let s = src_in(&d, "v.mp4");
        let target = d.join("v.dewarp-experimental.mp4");
        std::fs::write(&target, b"EARLIER RESULT").unwrap();
        let (out, mut f) = reserve_output(&s, &target).unwrap();
        use std::io::Write;
        f.write_all(b"new").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"EARLIER RESULT");
        assert_eq!(out.file_name().unwrap().to_string_lossy(), "v.dewarp-experimental-2.mp4");
        let (out3, _f3) = reserve_output(&s, &target).unwrap();
        assert_eq!(out3.file_name().unwrap().to_string_lossy(), "v.dewarp-experimental-3.mp4");
    }

    #[test]
    fn missing_source_is_an_error() {
        let d = tmp("missing");
        assert!(matches!(reserve_output(&d.join("nope.mp4"), &d.join("o.mp4")), Err(GuardError::SourceMissing(_))));
    }

    #[test]
    fn relative_paths_work() {
        let d = tmp("rel");
        let s = src_in(&d, "v.mp4");
        let rel_parent = std::env::current_dir().unwrap();
        let _ = rel_parent; // relative resolution is against the cwd; we only check the call does not panic
        let (out, _f) = reserve_output(&s, Path::new("v.dewarp-experimental.rel-test.mkv")).unwrap();
        let _ = std::fs::remove_file(out);
        assert!(untouched(&s));
    }
}
