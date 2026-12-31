//! Renaming and deleting screenshots (file + manifest logic without any UI, so it is unit-testable).
//!
//! * Rename: the virgin PNG in `Screenshots/` gets a new file name and the manifest record follows (`last_filename`, and
//!   `id` when it mirrored the file name). The record's `uuid` never changes, so annotations stay linked. Exports already
//!   written keep their old names. The video file is never touched.
//! * Delete: the virgin PNG, the exports that belong to it and its manifest record. Files go to the Recycle Bin / Trash
//!   (the `trash` crate); if that fails the files stay and the user is asked a second time whether to delete them
//!   permanently.

use crate::project::Project;
use crate::shots::Shot;
use std::path::{Path, PathBuf};

// ------------------------------------------------------------------------------------------------ rename validation

const RESERVED_DEVICE_NAMES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
const MAX_STEM_CHARS: usize = 150;

fn is_reserved(stem: &str) -> bool {
    // Windows also treats "CON.anything" as the device, so only the part before the first dot counts
    let base = stem.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    if RESERVED_DEVICE_NAMES.contains(&base.as_str()) {
        return true;
    }
    for prefix in ["COM", "LPT"] {
        if let Some(d) = base.strip_prefix(prefix) {
            if d.len() == 1 && matches!(d.as_bytes()[0], b'1'..=b'9') {
                return true;
            }
        }
    }
    false
}

/// Check a name typed by the user and return the clean stem (no `.png`). The error text is meant for the user.
pub fn validate_stem(input: &str) -> Result<String, String> {
    let mut s = input.trim();
    if s.len() >= 4 && s[s.len() - 4..].eq_ignore_ascii_case(".png") {
        s = s[..s.len() - 4].trim();
    }
    if s.is_empty() {
        return Err("The name cannot be empty.".into());
    }
    if let Some(c) = s.chars().find(|c| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')) {
        return Err(format!("A name cannot contain {c}  (not allowed: < > : \" / \\ | ? *)."));
    }
    if s.chars().any(|c| c.is_control()) {
        return Err("A name cannot contain control characters.".into());
    }
    if s.ends_with('.') || s.ends_with(' ') {
        return Err("A name cannot end with a dot or a space.".into());
    }
    if is_reserved(s) {
        return Err(format!("\"{}\" is a reserved name on Windows (CON, PRN, AUX, NUL, COM1-9, LPT1-9). Pick another.", s.split('.').next().unwrap_or(s)));
    }
    if s.chars().count() > MAX_STEM_CHARS {
        return Err(format!("The name is too long (more than {MAX_STEM_CHARS} characters)."));
    }
    Ok(s.to_string())
}

/// Another file in `dir` whose name equals `new_name` ignoring case (Windows is case-insensitive), other than the file
/// that is being renamed (`current_name`, so a case-only change is allowed).
pub fn find_clash(dir: &Path, new_name: &str, current_name: &str) -> Option<String> {
    let want = new_name.to_lowercase();
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).find(|n| n.to_lowercase() == want && n != current_name)
}

/// File name of the virgin for the user-visible name `base`: `<base> clean.png` for a v0.3 clean PNG, else `<base>.png`.
pub fn virgin_file_name(base: &str, stamp_burned_in: bool) -> String {
    if stamp_burned_in { format!("{base} clean.png") } else { format!("{base}.png") }
}

/// The renames a shot rename implies: (from, to) for the virgin and every export that belongs to it.
/// Exports keep everything after the old base (`" with notes 2 (clean).png"`), only the base changes.
fn planned_renames(dir: &Path, shot: &Shot, cur_name: &str, old_base: &str, new_base: &str) -> Vec<(String, String)> {
    let mut v = vec![(cur_name.to_string(), virgin_file_name(new_base, shot.stamp_burned_in))];
    for f in collect_exports(dir, old_base, &shot.uuid) {
        let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if name.len() >= old_base.len() && name.is_char_boundary(old_base.len()) {
            v.push((name.clone(), format!("{new_base}{}", &name[old_base.len()..])));
        }
    }
    v
}

/// Rename the virgin PNG `current` (in `Screenshots/`) so the screenshot is called `new_base` (`<new_base> clean.png`, or
/// `<new_base>.png` for a v0.2 virgin), rename its exports the same way (`<old> with notes 2.png` -> `<new> with notes 2.png`,
/// so the files stay paired) and update `shot`'s record in the manifest: `last_filename` always, `id` when it mirrored the
/// old base (and no other record has the new one). The record's `uuid` and the `FrameStep-Shot-ID` chunk never change, so
/// annotations stay linked. `new_base` must already have passed `validate_stem`. Nothing is overwritten: if any target name is
/// taken nothing is renamed; on any later error everything is renamed back. Returns the new virgin path.
pub fn rename_virgin(project: &Project, shot: &mut Shot, current: &Path, new_base: &str) -> Result<PathBuf, String> {
    let dir = current.parent().ok_or("bad path")?;
    let cur_name = current.file_name().ok_or("bad path")?.to_string_lossy().to_string();
    let new_name = virgin_file_name(new_base, shot.stamp_burned_in);
    if new_name == cur_name {
        return Ok(current.to_path_buf());
    }
    if !current.is_file() {
        return Err(format!("{cur_name} no longer exists."));
    }
    let cur_stem = cur_name.rsplit_once('.').map(|(s, _)| s.to_string()).unwrap_or_else(|| cur_name.clone());
    let old_base = crate::export::base_of_stem(&cur_stem, shot.stamp_burned_in);
    let plan = planned_renames(dir, shot, &cur_name, &old_base, new_base);
    for (i, (from, to)) in plan.iter().enumerate() {
        if let Some(other) = find_clash(dir, to, from) {
            return Err(format!("A file named \"{other}\" already exists in Screenshots. Pick another name (nothing was changed)."));
        }
        if plan[..i].iter().any(|(_, t)| t.to_lowercase() == to.to_lowercase()) {
            return Err(format!("Two of the files would both be called \"{to}\". Pick another name (nothing was changed)."));
        }
    }
    let mut done: Vec<&(String, String)> = vec![];
    for step in &plan {
        if let Err(e) = std::fs::rename(dir.join(&step.0), dir.join(&step.1)) {
            for (f, t) in done.iter().rev() {
                let _ = std::fs::rename(dir.join(t), dir.join(f));
            }
            return Err(format!("Cannot rename: {e}"));
        }
        done.push(step);
    }
    let new_path = dir.join(&new_name);
    let (old_id, old_last) = (shot.id.clone(), shot.last_filename.clone());
    shot.last_filename = new_name;
    if shot.id == old_base && !project.load_manifest().shots.iter().any(|s| s.uuid != shot.uuid && s.id == new_base) {
        shot.id = new_base.to_string();
    }
    if project.is_project_layout() {
        if let Err(e) = project.upsert_manifest_shot(shot) {
            for (f, t) in plan.iter().rev() {
                let _ = std::fs::rename(dir.join(t), dir.join(f));
            }
            shot.id = old_id;
            shot.last_filename = old_last;
            return Err(format!("Cannot update the project file: {e}"));
        }
    }
    Ok(new_path)
}

// ------------------------------------------------------------------------------------------------ delete

/// Does `file_name` look like an export of the screenshot called `base`?
/// `<base> clean N.png|jpg|jpeg` or `<base> with notes N[ (clean)].png|jpg|jpeg` (case-insensitive).
pub fn is_export_name_of(file_name: &str, base: &str) -> bool {
    let (name, base) = (file_name.to_lowercase(), base.to_lowercase());
    let Some(rest) = name.strip_prefix(&base) else { return false };
    let Some((body, ext)) = rest.rsplit_once('.') else { return false };
    if !matches!(ext, "png" | "jpg" | "jpeg") {
        return false;
    }
    for (word, companion) in [(" clean ", None), (" with notes ", Some(" (clean)"))] {
        if let Some(r) = body.strip_prefix(word) {
            let digits = r.chars().take_while(|c| c.is_ascii_digit()).count();
            if digits == 0 {
                continue;
            }
            let tail = &r[digits..];
            if tail.is_empty() || Some(tail) == companion {
                return true;
            }
        }
    }
    false
}

/// The exports in `dir` that belong to the screenshot `uuid` with virgin stem `stem`: PNGs whose tags say
/// `FrameStep-Role` = export / export-clean and whose `FrameStep-Source-Shot-ID` (or `FrameStep-Shot-ID`) is `uuid`;
/// JPEGs carry no tags, so they are matched by the exact name pattern only. The virgin itself is never in the list.
pub fn collect_exports(dir: &Path, base: &str, uuid: &str) -> Vec<PathBuf> {
    use crate::pngmeta::*;
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| p.file_name().map(|n| is_export_name_of(&n.to_string_lossy(), base)).unwrap_or(false))
        .filter(|p| {
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if ext != "png" {
                return true;
            }
            if uuid.is_empty() {
                return false;
            }
            let t = read_png_text(p);
            let role_ok = matches!(text_value(&t, KEY_ROLE).as_deref(), Some(ROLE_EXPORT) | Some(ROLE_EXPORT_CLEAN));
            let id = text_value(&t, KEY_SOURCE_SHOT_ID).or_else(|| text_value(&t, KEY_SHOT_ID));
            role_ok && id.as_deref() == Some(uuid)
        })
        .collect();
    out.sort();
    out
}

/// Move one file to the Recycle Bin (Windows) / Trash (Linux). Never deletes permanently.
pub fn trash_file(p: &Path) -> Result<(), String> {
    trash::delete(p).map_err(|e| e.to_string())
}

/// Delete a file for good (only used after the user confirmed that the Recycle Bin / Trash could not be used).
pub fn delete_permanently(p: &Path) -> Result<(), String> {
    std::fs::remove_file(p).map_err(|e| e.to_string())
}

pub type Trasher = dyn Fn(&Path) -> Result<(), String>;

/// What `delete_shot_files` did.
#[derive(Debug, Default, PartialEq)]
pub struct DeleteReport {
    /// Files moved to the trash (virgin first).
    pub trashed: Vec<PathBuf>,
    /// Exports that could not be trashed (they stay where they are).
    pub export_errors: Vec<String>,
}

/// Remove one screenshot's files via `trasher`: the virgin first - if that fails nothing else is touched and the error is
/// returned - then its exports (failures are collected in the report). A virgin that is already gone counts as removed.
/// In a legacy folder the virgin's `<id>.json` goes too. The caller removes the manifest record afterwards.
pub fn delete_shot_files(project: &Project, shot: &Shot, virgin: &Path, trasher: &Trasher) -> Result<DeleteReport, String> {
    let mut rep = DeleteReport::default();
    let name = virgin.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if virgin.exists() {
        trasher(virgin).map_err(|e| format!("{name}: {e}"))?;
        rep.trashed.push(virgin.to_path_buf());
    }
    if !project.is_project_layout() {
        let json = project.shot_json(&shot.id);
        if json.exists() {
            if let Err(e) = trasher(&json) {
                rep.export_errors.push(format!("{}: {e}", json.display()));
            } else {
                rep.trashed.push(json);
            }
        }
        return Ok(rep);
    }
    let stem = virgin.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let base = crate::export::base_of_stem(&stem, shot.stamp_burned_in);
    if let Some(dir) = virgin.parent() {
        for f in collect_exports(dir, &base, &shot.uuid) {
            match trasher(&f) {
                Ok(()) => rep.trashed.push(f),
                Err(e) => rep.export_errors.push(format!("{}: {e}", f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())),
            }
        }
    }
    Ok(rep)
}

impl Project {
    /// Remove the manifest records with these uuids (the PNGs are the caller's business).
    pub fn remove_manifest_shots(&self, uuids: &[String]) -> std::io::Result<()> {
        let mut m = self.load_manifest();
        let before = m.shots.len();
        m.shots.retain(|s| !uuids.contains(&s.uuid));
        if m.shots.len() != before {
            self.save_manifest(&m)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_accepts_normal_names_and_strips_png() {
        assert_eq!(validate_stem("  Orca breach 3  ").unwrap(), "Orca breach 3");
        assert_eq!(validate_stem("fluke.png").unwrap(), "fluke");
        assert_eq!(validate_stem("fluke.PNG ").unwrap(), "fluke");
        assert_eq!(validate_stem("a.b").unwrap(), "a.b");
        assert_eq!(validate_stem("Walvis – dag 1 (ü)").unwrap(), "Walvis – dag 1 (ü)");
    }

    #[test]
    fn validation_rejects_bad_names() {
        for bad in ["", "   ", ".png", " .PNG", "a<b", "a>b", "a:b", "a\"b", "a/b", "a\\b", "a|b", "a?b", "a*b", "a\tb", "a\u{7}b", "name.", "name..png", "bad ."] {
            assert!(validate_stem(bad).is_err(), "{bad:?} must be rejected");
        }
        for r in ["CON", "con", "Prn", "AUX", "nul", "COM1", "com9", "LPT1", "lpt9", "con.png", "NUL.txt", "con .png"] {
            assert!(validate_stem(r).is_err(), "{r:?} is reserved");
        }
        for ok in ["COM0", "COM10", "CONSOLE", "LPT", "aux2", "my con"] {
            assert!(validate_stem(ok).is_ok(), "{ok:?} is fine");
        }
        assert!(validate_stem(&"x".repeat(MAX_STEM_CHARS + 1)).is_err());
        assert!(validate_stem("x/y").unwrap_err().contains('/'));
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("framestep-shotops-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn clash_is_case_insensitive_but_ignores_the_file_itself() {
        let d = tmp("clash");
        std::fs::write(d.join("Foo.png"), b"1").unwrap();
        std::fs::write(d.join("bar.png"), b"2").unwrap();
        assert_eq!(find_clash(&d, "BAR.png", "Foo.png"), Some("bar.png".into()));
        assert_eq!(find_clash(&d, "foo.png", "Foo.png"), None, "case-only change of the same file");
        assert_eq!(find_clash(&d, "new.png", "Foo.png"), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn export_name_patterns() {
        let s = "clip_5s_frame1";
        for yes in [
            "clip_5s_frame1 clean 1.png",
            "clip_5s_frame1 clean 12.png",
            "clip_5s_frame1 with notes 3.jpg",
            "clip_5s_frame1 with notes 3 (clean).JPG",
            "CLIP_5s_frame1 With Notes 1.png",
        ] {
            assert!(is_export_name_of(yes, s), "{yes}");
        }
        for no in [
            "clip_5s_frame1.png",
            "clip_5s_frame1 clean .png",
            "clip_5s_frame1 clean.png",
            "clip_5s_frame1 clean 1 (unstamped).png",
            "clip_5s_frame1 clean 1 (clean).png",
            "clip_5s_frame1 with notes 1 (unstamped).png",
            "clip_5s_frame1 clean 1 clean 1.png",
            "clip_5s_frame1_2 clean 1.png",
            "clip_5s_frame1 clean 1.gif",
            "other clean 1.png",
            "clip_5s_frame1 clean 1x.png",
        ] {
            assert!(!is_export_name_of(no, s), "{no}");
        }
    }
}
