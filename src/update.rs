//! Update check against the public GitHub release feed, and (Windows) the sha256-verified installer download.
//!
//! * Feed: `https://api.github.com/repos/Ethan-Poag/framestep/releases/latest` (override with `FRAMESTEP_UPDATE_FEED`, used by tests).
//! * Release assets (see docs/UPDATES.md): `FrameStep-Setup-v<ver>.exe` + `.sha256` (installer), `FrameStep-Windows-v<ver>.zip` + `.sha256` (portable).
//! * Everything here is quiet on failure: offline, rate limited, 404 (no release yet) - the callers just show nothing for automatic checks.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::Arc;
use std::time::Duration;

pub const REPO_API: &str = "https://api.github.com/repos/Ethan-Poag/framestep/releases/latest";
pub const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;
const TIMEOUT: Duration = Duration::from_secs(6);

pub fn feed_url() -> String {
    std::env::var("FRAMESTEP_UPDATE_FEED").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| REPO_API.to_string())
}

/// The running version (env `FRAMESTEP_CURRENT_VERSION` overrides it so the update flow can be tested).
pub fn current_version() -> String {
    std::env::var("FRAMESTEP_CURRENT_VERSION").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
}

// ---------------------------------------------------------------- semver

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub core: [u64; 3],
    pub pre: Vec<String>,
}

impl Version {
    /// Parse `v1.2.3`, `1.2.3-beta.1`, `1.2` (missing parts are 0). Build metadata (`+...`) is ignored.
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim().trim_start_matches(['v', 'V']);
        let s = s.split('+').next()?;
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, p.split('.').map(|x| x.to_string()).collect::<Vec<_>>()),
            None => (s, vec![]),
        };
        let mut nums = [0u64; 3];
        let parts: Vec<&str> = core.split('.').collect();
        if parts.is_empty() || parts.len() > 3 {
            return None;
        }
        for (i, p) in parts.iter().enumerate() {
            nums[i] = p.parse().ok()?;
        }
        if pre.iter().any(|p| p.is_empty()) {
            return None;
        }
        Some(Version { core: nums, pre })
    }
}

impl Ord for Version {
    fn cmp(&self, o: &Self) -> Ordering {
        self.core.cmp(&o.core).then_with(|| match (self.pre.is_empty(), o.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater, // 1.0.0 > 1.0.0-rc
            (false, true) => Ordering::Less,
            (false, false) => {
                for (a, b) in self.pre.iter().zip(&o.pre) {
                    let ord = match (a.parse::<u64>(), b.parse::<u64>()) {
                        (Ok(x), Ok(y)) => x.cmp(&y),
                        (Ok(_), Err(_)) => Ordering::Less, // numeric identifiers sort before alphanumeric
                        (Err(_), Ok(_)) => Ordering::Greater,
                        _ => a.cmp(b),
                    };
                    if ord != Ordering::Equal {
                        return ord;
                    }
                }
                self.pre.len().cmp(&o.pre.len())
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// Is `candidate` strictly newer than `current`? Unparsable versions are never "newer".
pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (Version::parse(candidate), Version::parse(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// Once-a-day rule for the automatic check.
pub fn check_due(now_secs: u64, last_check: u64, auto_enabled: bool) -> bool {
    auto_enabled && (last_check == 0 || now_secs.saturating_sub(last_check) >= CHECK_INTERVAL_SECS || last_check > now_secs + 3600)
}

// ---------------------------------------------------------------- release feed

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    /// Version without the leading `v`.
    pub version: String,
    pub tag: String,
    pub notes: String,
    pub page_url: String,
    pub installer: Option<Asset>,
    pub installer_sha: Option<Asset>,
    pub zip: Option<Asset>,
    pub zip_sha: Option<Asset>,
}

#[derive(Deserialize)]
struct RawAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<RawAsset>,
}

pub fn parse_release(json: &str) -> Result<UpdateInfo, String> {
    let r: RawRelease = serde_json::from_str(json).map_err(|e| format!("bad release data: {e}"))?;
    if r.draft {
        return Err("draft release".into());
    }
    let _ = r.prerelease; // the "latest" endpoint never returns pre-releases; if a feed does, the semver rules decide
    let version = r.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    let find = |pred: &dyn Fn(&str) -> bool| r.assets.iter().find(|a| pred(&a.name)).map(|a| Asset { name: a.name.clone(), url: a.browser_download_url.clone(), size: a.size });
    // Always the VERSIONED assets of this release. The stable `FrameStep-Setup.exe` (for the website's download button) is
    // ignored here whatever the asset order: the updater must verify exactly the version it announced.
    let installer_name = format!("FrameStep-Setup-v{version}.exe");
    let zip_name = format!("FrameStep-Windows-v{version}.zip");
    let installer = find(&|n| n == installer_name);
    let zip = find(&|n| n == zip_name);
    let sha_for = |a: &Option<Asset>| a.as_ref().and_then(|a| find(&|n| n == format!("{}.sha256", a.name)));
    let (installer_sha, zip_sha) = (sha_for(&installer), sha_for(&zip));
    Ok(UpdateInfo { page_url: r.html_url.unwrap_or_default(), notes: r.body.unwrap_or_default(), tag: r.tag_name, version, installer, installer_sha, zip, zip_sha })
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(TIMEOUT).timeout_read(TIMEOUT).timeout_write(TIMEOUT).user_agent(&format!("FrameStep/{}", env!("CARGO_PKG_VERSION"))).build()
}

/// Fetch the latest release. `Ok(None)` = no release published (404). Network trouble = `Err`.
pub fn fetch_latest(url: &str) -> Result<Option<UpdateInfo>, String> {
    match agent().get(url).set("Accept", "application/vnd.github+json").call() {
        Ok(resp) => {
            let text = resp.into_string().map_err(|e| e.to_string())?;
            parse_release(&text).map(Some)
        }
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(ureq::Error::Status(code, _)) => Err(format!("server answered {code}")),
        Err(e) => Err(e.to_string()),
    }
}

/// Result of a check against the running version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckOutcome {
    Newer(UpdateInfo),
    UpToDate,
}

pub fn check(url: &str, current: &str) -> Result<CheckOutcome, String> {
    match fetch_latest(url)? {
        Some(info) if is_newer(&info.version, current) => Ok(CheckOutcome::Newer(info)),
        _ => Ok(CheckOutcome::UpToDate),
    }
}

// ---------------------------------------------------------------- download + verify

#[derive(Debug, PartialEq, Eq)]
pub enum DownloadError {
    ChecksumMismatch { expected: String, actual: String },
    MissingChecksum,
    BadChecksumFile,
    Network(String),
    Io(String),
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DownloadError::ChecksumMismatch { expected, actual } => write!(f, "The downloaded file does not match its checksum (expected {expected}, got {actual}). It was deleted and nothing was installed."),
            DownloadError::MissingChecksum => write!(f, "This release has no checksum file, so the download cannot be verified. Nothing was installed."),
            DownloadError::BadChecksumFile => write!(f, "The checksum file of this release is not valid. Nothing was installed."),
            DownloadError::Network(e) => write!(f, "Download failed: {e}"),
            DownloadError::Io(e) => write!(f, "Cannot save the download: {e}"),
        }
    }
}

/// Take the 64-hex-digit hash out of a `.sha256` file (`<hash>  <file>` or just `<hash>`).
pub fn parse_sha256_file(text: &str) -> Option<String> {
    let tok = text.split_whitespace().next()?.trim_start_matches('\u{feff}').to_ascii_lowercase();
    (tok.len() == 64 && tok.bytes().all(|b| b.is_ascii_hexdigit())).then_some(tok)
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Shared progress of a running download.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        let t = self.total.load(AtomicOrdering::Relaxed);
        if t == 0 { 0.0 } else { (self.done.load(AtomicOrdering::Relaxed) as f32 / t as f32).min(1.0) }
    }
}

/// Verify `file` against the expected hash; deletes the file on mismatch.
pub fn verify_file(file: &Path, expected_hex: &str) -> Result<(), DownloadError> {
    let actual = sha256_file(file).map_err(|e| DownloadError::Io(e.to_string()))?;
    if actual.eq_ignore_ascii_case(expected_hex) {
        Ok(())
    } else {
        let _ = std::fs::remove_file(file);
        Err(DownloadError::ChecksumMismatch { expected: expected_hex.to_ascii_lowercase(), actual })
    }
}

/// Download `asset` into `dir`, verify it against `sha_asset` and return the path. A file that fails the
/// check is deleted. Without a checksum asset the download is refused.
pub fn download_verified(asset: &Asset, sha_asset: Option<&Asset>, dir: &Path, progress: Arc<Progress>) -> Result<PathBuf, DownloadError> {
    let sha_asset = sha_asset.ok_or(DownloadError::MissingChecksum)?;
    let sha_text = agent().get(&sha_asset.url).call().map_err(|e| DownloadError::Network(e.to_string()))?.into_string().map_err(|e| DownloadError::Network(e.to_string()))?;
    let expected = parse_sha256_file(&sha_text).ok_or(DownloadError::BadChecksumFile)?;
    std::fs::create_dir_all(dir).map_err(|e| DownloadError::Io(e.to_string()))?;
    let final_path = dir.join(&asset.name);
    let part = dir.join(format!("{}.part", asset.name));
    let resp = ureq::AgentBuilder::new().timeout_connect(TIMEOUT).timeout_read(Duration::from_secs(30)).build().get(&asset.url).call().map_err(|e| DownloadError::Network(e.to_string()))?;
    let total = resp.header("Content-Length").and_then(|v| v.parse::<u64>().ok()).unwrap_or(asset.size);
    progress.total.store(total, AtomicOrdering::Relaxed);
    {
        let mut out = std::fs::File::create(&part).map_err(|e| DownloadError::Io(e.to_string()))?;
        let mut reader = resp.into_reader();
        let mut buf = vec![0u8; 1 << 16];
        loop {
            let n = reader.read(&mut buf).map_err(|e| DownloadError::Network(e.to_string()))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| DownloadError::Io(e.to_string()))?;
            progress.done.fetch_add(n as u64, AtomicOrdering::Relaxed);
        }
        out.flush().map_err(|e| DownloadError::Io(e.to_string()))?;
    }
    verify_file(&part, &expected)?;
    let _ = std::fs::remove_file(&final_path);
    std::fs::rename(&part, &final_path).map_err(|e| DownloadError::Io(e.to_string()))?;
    Ok(final_path)
}

pub fn staging_dir() -> PathBuf {
    std::env::temp_dir().join("FrameStep-update")
}

// ---------------------------------------------------------------- applying

/// Run the downloaded installer silently; it waits for this process (`pid`) to exit, installs over the old
/// version (keeping a backup in `previous\`), and starts the new FrameStep. Windows only.
pub fn apply_installer(installer: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        std::process::Command::new(installer)
            .arg("/S")
            .arg(format!("/UPDATE={}", std::process::id()))
            .arg("/RELAUNCH=1")
            .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("cannot start the installer: {e}"))
    }
    #[cfg(not(windows))]
    {
        let _ = installer;
        Err("automatic updates are only available on Windows".into())
    }
}

// ---------------------------------------------------------------- Linux (source build) instructions

/// The folder this binary was built from, if it still exists (source builds).
pub fn detect_repo() -> Option<PathBuf> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    (p.join(".git").exists() && p.join("Cargo.toml").exists()).then_some(p)
}

/// Copyable shell command that updates a source build.
pub fn linux_update_command(repo: Option<&Path>) -> String {
    let dir = repo.map(|p| p.display().to_string()).unwrap_or_else(|| "<your framestep source folder>".to_string());
    format!("cd \"{dir}\" && git pull && cargo build --release && install -m755 target/release/framestep ~/.local/bin/framestep")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_parsing() {
        assert_eq!(Version::parse("v0.1.3").unwrap().core, [0, 1, 3]);
        assert_eq!(Version::parse("0.1.2-test").unwrap().pre, vec!["test"]);
        assert_eq!(Version::parse("1.2").unwrap().core, [1, 2, 0]);
        assert_eq!(Version::parse("V2.0.0+build5").unwrap().core, [2, 0, 0]);
        assert!(Version::parse("").is_none() && Version::parse("a.b.c").is_none() && Version::parse("1.2.3.4").is_none() && Version::parse("1.0.0-").is_none());
    }

    #[test]
    fn version_comparison_follows_semver() {
        assert!(is_newer("0.1.3", "0.1.2"));
        assert!(is_newer("v0.1.3", "0.1.2-test"), "0.1.2-test -> 0.1.3");
        assert!(is_newer("0.1.2", "0.1.2-test"), "a release is newer than its pre-release");
        assert!(!is_newer("0.1.2-test", "0.1.2"));
        assert!(!is_newer("0.1.3", "0.1.3"), "same version is not an update");
        assert!(!is_newer("0.1.2", "0.1.3"), "older is not an update");
        assert!(is_newer("0.2.0", "0.1.99") && is_newer("1.0.0", "0.99.99"));
        assert!(is_newer("0.10.0", "0.9.0"), "numeric, not lexical");
        assert!(is_newer("1.0.0-rc.2", "1.0.0-rc.1") && is_newer("1.0.0-rc.1", "1.0.0-beta.9") && is_newer("1.0.0-beta.2", "1.0.0-beta.1"));
        assert!(is_newer("1.0.0-alpha.1", "1.0.0-alpha"), "longer pre-release set wins");
        assert!(is_newer("1.0.0-beta", "1.0.0-2"), "alphanumeric after numeric");
        assert!(!is_newer("garbage", "0.1.2") && !is_newer("0.1.3", "garbage"), "unparsable never triggers an update");
    }

    #[test]
    fn dev_prerelease_builds_do_not_offer_the_older_release() {
        // 0.1.5-dev.1 is newer than 0.1.4, so a dev build must never be told "0.1.4 is available"
        assert!(!is_newer("0.1.4", "0.1.5-dev.1"));
        assert!(!is_newer("v0.1.4", "0.1.5-dev.1"));
        assert!(is_newer("0.1.5-dev.1", "0.1.4"), "semver: 0.1.5-dev.1 > 0.1.4");
        assert!(is_newer("0.1.5", "0.1.5-dev.1"), "the final 0.1.5 is an update for the dev build");
        assert!(!is_newer("0.1.5-dev.1", "0.1.5"));
        assert!(is_newer("0.1.5-dev.2", "0.1.5-dev.1") && !is_newer("0.1.5-dev.1", "0.1.5-dev.2"));
        assert!(!is_newer("0.1.5-dev.1", "0.1.5-dev.1"));
        // the version this crate is built with parses and behaves accordingly
        let cur = env!("CARGO_PKG_VERSION");
        assert!(Version::parse(cur).is_some());
        if cur.contains("-dev") {
            assert!(!is_newer("0.1.4", cur));
        }
        // and the whole check path: a feed that only has 0.1.4 gives "up to date" for 0.1.5-dev.1
        let feed = r#"{"tag_name":"v0.1.4","assets":[{"name":"FrameStep-Setup-v0.1.4.exe","browser_download_url":"u"}]}"#;
        let info = parse_release(feed).unwrap();
        assert!(!is_newer(&info.version, "0.1.5-dev.1"));
    }

    #[test]
    fn once_a_day_rule() {
        let day = CHECK_INTERVAL_SECS;
        assert!(check_due(1_000_000, 0, true), "never checked");
        assert!(!check_due(1_000_000, 1_000_000 - 60, true), "just checked");
        assert!(!check_due(1_000_000, 1_000_000 - day + 1, true));
        assert!(check_due(1_000_000, 1_000_000 - day, true));
        assert!(!check_due(1_000_000, 0, false), "automatic checks disabled");
        assert!(check_due(1_000_000, 9_999_999, true), "clock went backwards: check again");
    }

    const RELEASE: &str = r#"{"tag_name":"v0.1.3","name":"FrameStep 0.1.3","body":"- crisp annotations\n- installer","html_url":"https://github.com/Ethan-Poag/framestep/releases/tag/v0.1.3","draft":false,"prerelease":false,
      "assets":[{"name":"FrameStep-Windows-v0.1.3.zip","browser_download_url":"http://x/z.zip","size":10},{"name":"FrameStep-Windows-v0.1.3.zip.sha256","browser_download_url":"http://x/z.sha","size":90},
                {"name":"FrameStep-Setup-v0.1.3.exe","browser_download_url":"http://x/s.exe","size":20},{"name":"FrameStep-Setup-v0.1.3.exe.sha256","browser_download_url":"http://x/s.sha","size":90}]}"#;

    #[test]
    fn release_json_is_parsed_with_asset_matching() {
        let i = parse_release(RELEASE).unwrap();
        assert_eq!((i.version.as_str(), i.tag.as_str()), ("0.1.3", "v0.1.3"));
        assert!(i.notes.contains("installer"));
        assert_eq!(i.installer.as_ref().unwrap().url, "http://x/s.exe");
        assert_eq!(i.installer_sha.as_ref().unwrap().url, "http://x/s.sha");
        assert_eq!(i.zip.as_ref().unwrap().name, "FrameStep-Windows-v0.1.3.zip");
        assert_eq!(i.zip_sha.as_ref().unwrap().name, "FrameStep-Windows-v0.1.3.zip.sha256");
        // missing checksum asset stays None; drafts and junk are rejected
        let no_sha = r#"{"tag_name":"v0.1.4","assets":[{"name":"FrameStep-Setup-v0.1.4.exe","browser_download_url":"u"}]}"#;
        let i = parse_release(no_sha).unwrap();
        assert!(i.installer.is_some() && i.installer_sha.is_none());
        assert!(parse_release(r#"{"tag_name":"v1","draft":true}"#).is_err());
        assert!(parse_release("<html>rate limited</html>").is_err());
    }

    #[test]
    fn updater_uses_the_versioned_installer_not_the_stable_download_name() {
        let versioned = r#"{"name":"FrameStep-Setup-v0.1.3.exe","browser_download_url":"http://x/versioned.exe","size":1}"#;
        let versioned_sha = r#"{"name":"FrameStep-Setup-v0.1.3.exe.sha256","browser_download_url":"http://x/versioned.sha","size":1}"#;
        let stable = r#"{"name":"FrameStep-Setup.exe","browser_download_url":"http://x/stable.exe","size":1}"#;
        let stable_sha = r#"{"name":"FrameStep-Setup.exe.sha256","browser_download_url":"http://x/stable.sha","size":1}"#;
        let zip = r#"{"name":"FrameStep-Windows-v0.1.3.zip","browser_download_url":"http://x/z.zip","size":1}"#;
        // all orders of the assets give the same answer
        let orders: [&[&str]; 4] = [&[versioned, versioned_sha, stable, stable_sha, zip], &[stable, stable_sha, versioned, versioned_sha, zip], &[stable_sha, stable, versioned_sha, versioned, zip], &[zip, stable, versioned_sha, stable_sha, versioned]];
        for o in orders {
            let json = format!(r#"{{"tag_name":"v0.1.3","assets":[{}]}}"#, o.join(","));
            let i = parse_release(&json).unwrap();
            assert_eq!(i.installer.as_ref().unwrap().url, "http://x/versioned.exe", "{o:?}");
            assert_eq!(i.installer_sha.as_ref().unwrap().url, "http://x/versioned.sha");
            assert_eq!(i.zip.as_ref().unwrap().url, "http://x/z.zip");
        }
        // a release that only has the unversioned installer offers no automatic update (nothing to verify against its version)
        let json = format!(r#"{{"tag_name":"v0.1.3","assets":[{stable},{stable_sha}]}}"#);
        let i = parse_release(&json).unwrap();
        assert!(i.installer.is_none() && i.installer_sha.is_none());
        // an installer of another version attached to the release is not used either
        let other = r#"{"name":"FrameStep-Setup-v0.1.2.exe","browser_download_url":"http://x/old.exe","size":1}"#;
        let json = format!(r#"{{"tag_name":"v0.1.3","assets":[{other},{stable}]}}"#);
        assert!(parse_release(&json).unwrap().installer.is_none());
        // versioned installer without its own checksum: the stable file's checksum is NOT substituted
        let json = format!(r#"{{"tag_name":"v0.1.3","assets":[{versioned},{stable_sha}]}}"#);
        let i = parse_release(&json).unwrap();
        assert!(i.installer.is_some() && i.installer_sha.is_none());
    }

    #[test]
    fn checksum_file_parsing() {
        let h = "a".repeat(64);
        assert_eq!(parse_sha256_file(&format!("{h}  FrameStep-Setup-v0.1.3.exe\n")), Some(h.clone()));
        assert_eq!(parse_sha256_file(&h.to_uppercase()), Some(h.clone()));
        assert_eq!(parse_sha256_file(&format!("\u{feff}{h}")), Some(h));
        assert_eq!(parse_sha256_file("deadbeef"), None);
        assert_eq!(parse_sha256_file(""), None);
        assert_eq!(parse_sha256_file(&format!("{}g", "a".repeat(63))), None);
    }

    #[test]
    fn checksum_verification_accepts_the_right_hash_and_deletes_on_mismatch() {
        let dir = std::env::temp_dir().join(format!("fs-upd-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.bin");
        std::fs::write(&f, b"hello").unwrap();
        // sha256("hello")
        let good = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        assert_eq!(sha256_file(&f).unwrap(), good);
        assert!(verify_file(&f, good).is_ok());
        assert!(verify_file(&f, &good.to_uppercase()).is_ok());
        let err = verify_file(&f, &"0".repeat(64)).unwrap_err();
        assert!(matches!(err, DownloadError::ChecksumMismatch { .. }));
        assert!(err.to_string().contains("nothing was installed"));
        assert!(!f.exists(), "a file that fails verification is deleted");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn linux_command_uses_the_repo_when_known() {
        let c = linux_update_command(Some(Path::new("/home/me/framestep")));
        assert_eq!(c, "cd \"/home/me/framestep\" && git pull && cargo build --release && install -m755 target/release/framestep ~/.local/bin/framestep");
        assert!(linux_update_command(None).contains("<your framestep source folder>"));
    }
}
