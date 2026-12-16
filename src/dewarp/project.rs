//! `.framestep/dewarp/<video>.json`: a log of every dewarp run/export for one video.

use super::Params;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunRecord {
    /// "preview" | "frame-export" | "video-export"
    pub kind: String,
    pub algorithm_version: String,
    pub app_version: String,
    pub timestamp_utc: String,
    pub timestamp_unix: u64,
    pub source_file: String,
    pub first_frame: usize,
    pub last_frame: usize,
    pub frames_processed: usize,
    pub params: Params,
    pub mean_displacement_px: Option<f32>,
    pub max_displacement_px: Option<f32>,
    pub outputs: Vec<String>,
    pub note: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DewarpLog {
    pub label: String,
    pub video: String,
    pub runs: Vec<RunRecord>,
}

pub fn log_path(project_root: &Path, video_file: &str) -> PathBuf {
    project_root.join("dewarp").join(format!("{}.json", crate::shots::sanitize(video_file)))
}

/// Append a record (atomic write; a corrupt old file is kept as `.bak`).
pub fn append(project_root: &Path, video_file: &str, rec: RunRecord) -> std::io::Result<PathBuf> {
    let path = log_path(project_root, video_file);
    let mut log = match std::fs::read(&path) {
        Ok(b) => match serde_json::from_slice::<DewarpLog>(&b) {
            Ok(l) => l,
            Err(_) => {
                let _ = std::fs::write(path.with_extension("json.bak"), b);
                DewarpLog::default()
            }
        },
        Err(_) => DewarpLog::default(),
    };
    log.label = super::PROCESSED_LABEL_ASCII.to_string();
    log.video = video_file.to_string();
    log.runs.push(rec);
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(&log).map_err(std::io::Error::other)?)?;
    std::fs::rename(&tmp, &path)?;
    Ok(path)
}

/// `YYYY-MM-DDTHH:MM:SSZ` from unix seconds (UTC).
pub fn iso_utc(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    // civil-from-days (Howard Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

pub fn record(kind: &str, source_file: &str, first: usize, last: usize, frames: usize, params: &Params, stats: Option<(f32, f32)>, outputs: Vec<String>, note: &str) -> RunRecord {
    let now = crate::project::unix_now();
    RunRecord {
        kind: kind.into(),
        algorithm_version: super::ALGORITHM_VERSION.into(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        timestamp_utc: iso_utc(now),
        timestamp_unix: now,
        source_file: source_file.into(),
        first_frame: first,
        last_frame: last,
        frames_processed: frames,
        params: params.clone(),
        mean_displacement_px: stats.map(|s| s.0),
        max_displacement_px: stats.map(|s| s.1),
        outputs,
        note: note.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn iso_dates() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc(1_765_889_460), "2025-12-16T12:51:00Z");
        assert_eq!(iso_utc(951_782_400), "2000-02-29T00:00:00Z");
    }
}
