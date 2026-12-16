//! Update check / download / verification against a fake local release feed (no internet needed).

use framestep::app::FrameStepApp;
use framestep::state_update::UpdateState;
use framestep::update::{self, Asset, CheckOutcome, DownloadError, Progress};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Tiny HTTP server: path -> (status, body). Returns the base URL.
fn serve(routes: HashMap<String, (u16, Vec<u8>)>) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let routes = routes.clone();
            std::thread::spawn(move || {
                let mut s = s;
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                let (code, body) = routes.get(&path).cloned().unwrap_or((404, b"{}".to_vec()));
                let head = format!("HTTP/1.1 {code} X\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
            });
        }
    });
    format!("http://127.0.0.1:{port}")
}

const FAKE_INSTALLER: &[u8] = b"MZ this is a fake installer payload for the update test";

fn sha(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Feed + assets. `sha_override` replaces the published hash (to simulate a corrupted download).
fn feed(version: &str, sha_override: Option<String>, with_sha: bool) -> String {
    // we need our own base URL inside the JSON, so bind first, then fill the routes
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}");
    let hash = sha_override.unwrap_or_else(|| sha(FAKE_INSTALLER));
    let mut assets = vec![format!(r#"{{"name":"FrameStep-Setup-v{version}.exe","browser_download_url":"{base}/setup.exe","size":{}}}"#, FAKE_INSTALLER.len())];
    if with_sha {
        assets.push(format!(r#"{{"name":"FrameStep-Setup-v{version}.exe.sha256","browser_download_url":"{base}/setup.exe.sha256","size":90}}"#));
    }
    let json = format!(r#"{{"tag_name":"v{version}","name":"FrameStep {version}","body":"- fake notes","html_url":"{base}/page","assets":[{}]}}"#, assets.join(","));
    let mut routes: HashMap<String, (u16, Vec<u8>)> = HashMap::new();
    routes.insert("/latest".into(), (200, json.into_bytes()));
    routes.insert("/setup.exe".into(), (200, FAKE_INSTALLER.to_vec()));
    routes.insert("/setup.exe.sha256".into(), (200, format!("{hash}  FrameStep-Setup-v{version}.exe\n").into_bytes()));
    routes.insert("/garbage".into(), (200, b"<html>rate limit</html>".to_vec()));
    routes.insert("/forbidden".into(), (403, b"{}".to_vec()));
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let routes = routes.clone();
            std::thread::spawn(move || {
                let mut s = s;
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                let (code, body) = routes.get(&path).cloned().unwrap_or((404, b"{}".to_vec()));
                let head = format!("HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
            });
        }
    });
    base
}

fn tmp(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("fs-update-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn check_reports_newer_up_to_date_missing_release_and_errors() {
    let base = feed("0.1.3", None, true);
    let url = format!("{base}/latest");
    match update::check(&url, "0.1.2-test").unwrap() {
        CheckOutcome::Newer(i) => {
            assert_eq!(i.version, "0.1.3");
            assert!(i.notes.contains("fake notes"));
            assert!(i.installer.is_some() && i.installer_sha.is_some());
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(update::check(&url, "0.1.3").unwrap(), CheckOutcome::UpToDate);
    assert_eq!(update::check(&url, "0.2.0").unwrap(), CheckOutcome::UpToDate, "running a newer build than the release");
    // no release published yet (404) is just "up to date"
    assert_eq!(update::check(&format!("{base}/nothing"), "0.1.2").unwrap(), CheckOutcome::UpToDate);
    // garbage / rate limit / server error -> Err (callers stay silent)
    assert!(update::check(&format!("{base}/garbage"), "0.1.2").is_err());
    assert!(update::check(&format!("{base}/forbidden"), "0.1.2").is_err());
    // offline: nothing listens
    let t0 = Instant::now();
    assert!(update::check("http://127.0.0.1:9/latest", "0.1.2").is_err());
    assert!(t0.elapsed() < Duration::from_secs(8), "short timeout");
}

fn assets_of(base: &str) -> (Asset, Option<Asset>) {
    let i = match update::check(&format!("{base}/latest"), "0.1.2-test").unwrap() {
        CheckOutcome::Newer(i) => i,
        o => panic!("{o:?}"),
    };
    (i.installer.unwrap(), i.installer_sha)
}

#[test]
fn download_is_verified_and_progress_reaches_100_percent() {
    let base = feed("0.1.3", None, true);
    let (inst, sha_a) = assets_of(&base);
    let dir = tmp("dl");
    let progress = Arc::new(Progress::default());
    let path = update::download_verified(&inst, sha_a.as_ref(), &dir, progress.clone()).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), FAKE_INSTALLER);
    assert_eq!(path.file_name().unwrap().to_string_lossy(), "FrameStep-Setup-v0.1.3.exe");
    assert!((progress.fraction() - 1.0).abs() < 1e-6);
    assert!(!dir.join("FrameStep-Setup-v0.1.3.exe.part").exists());
}

#[test]
fn checksum_failure_deletes_the_download_and_installs_nothing() {
    let dir = tmp("bad");
    // wrong hash published
    let base = feed("0.1.3", Some("0".repeat(64)), true);
    let (inst, sha_a) = assets_of(&base);
    let err = update::download_verified(&inst, sha_a.as_ref(), &dir, Arc::new(Progress::default())).unwrap_err();
    assert!(matches!(err, DownloadError::ChecksumMismatch { .. }), "{err:?}");
    assert!(std::fs::read_dir(&dir).unwrap().next().is_none(), "no installer (and no .part file) left behind");
    // checksum file that is not a hash
    let base = feed("0.1.3", Some("not-a-hash".into()), true);
    let (inst, sha_a) = assets_of(&base);
    assert_eq!(update::download_verified(&inst, sha_a.as_ref(), &dir, Arc::new(Progress::default())).unwrap_err(), DownloadError::BadChecksumFile);
    assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
    // release without a checksum asset: refused before downloading anything
    let base = feed("0.1.3", None, false);
    let (inst, sha_a) = assets_of(&base);
    assert!(sha_a.is_none());
    assert_eq!(update::download_verified(&inst, None, &dir, Arc::new(Progress::default())).unwrap_err(), DownloadError::MissingChecksum);
    assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
    // unreachable asset
    let dead = Asset { name: "x.exe".into(), url: "http://127.0.0.1:9/x".into(), size: 1 };
    assert!(matches!(update::download_verified(&dead, Some(&dead), &dir, Arc::new(Progress::default())), Err(DownloadError::Network(_))));
    let _ = serve(HashMap::new());
}

/// Environment variables are process-wide: the AppState flows run in ONE test, serialised.
static ENV: Mutex<()> = Mutex::new(());

fn wait<F: FnMut(&mut FrameStepApp) -> bool>(app: &mut FrameStepApp, mut cond: F) {
    let t0 = Instant::now();
    while !cond(app) {
        app.st.poll_update();
        assert!(t0.elapsed() < Duration::from_secs(15), "timeout; state {:?}", app.st.update_state);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn app_flow_manual_auto_skip_and_offline() {
    let _g = ENV.lock().unwrap();
    let base = feed("0.1.3", None, true);
    std::env::set_var("FRAMESTEP_UPDATE_FEED", format!("{base}/latest"));
    std::env::set_var("FRAMESTEP_CURRENT_VERSION", "0.1.2-test");
    let ctx = egui::Context::default();
    let cfg = tmp("cfg");
    let mut app = FrameStepApp::new_with_settings_dir(&ctx, None, None, cfg.clone());
    app.st.welcome_open = false;
    assert!(app.st.settings.auto_update_check);

    // Tests (and a disabled start-up check) never touch the network on their own
    app.st.poll_update();
    assert_eq!(app.st.update_state, UpdateState::Idle);

    // manual check -> dialog with the release
    app.st.check_for_updates(true);
    wait(&mut app, |a| matches!(a.st.update_state, UpdateState::Available(_)));
    assert!(app.st.update_dialog_open);
    assert!(app.st.settings.last_update_check > 0, "check time recorded (once-a-day rule)");
    // skip this version: remembered, dialog closed
    app.st.skip_update_version();
    assert!(!app.st.update_dialog_open);
    assert_eq!(app.st.settings.skipped_version.as_deref(), Some("0.1.3"));

    // automatic check respects 'skip' and the once-a-day rule
    app.st.update_rt.startup_check_enabled = true;
    app.st.settings.last_update_check = 0;
    app.st.poll_update();
    wait(&mut app, |a| a.st.update_rt.check_rx.is_none());
    assert!(!app.st.update_dialog_open, "skipped version: no automatic prompt");
    let stamp = app.st.settings.last_update_check;
    assert!(stamp > 0);
    app.st.update_rt.startup_check_done = false;
    app.st.poll_update();
    assert!(app.st.update_rt.check_rx.is_none(), "checked less than a day ago: no new request");
    // ... but a manual check still shows the skipped version
    app.st.check_for_updates(true);
    wait(&mut app, |a| matches!(a.st.update_state, UpdateState::Available(_)));
    assert!(app.st.update_dialog_open);
    app.st.close_update_dialog();

    // another version appears -> automatic prompt again
    app.st.settings.skipped_version = Some("0.0.1".into());
    app.st.settings.last_update_check = 0;
    app.st.update_rt.startup_check_done = false;
    app.st.poll_update();
    wait(&mut app, |a| a.st.update_dialog_open);
    assert!(matches!(app.st.update_state, UpdateState::Available(_)));
    app.st.close_update_dialog();

    // automatic checks can be switched off
    app.st.settings.auto_update_check = false;
    app.st.settings.last_update_check = 0;
    app.st.update_rt.startup_check_done = false;
    app.st.poll_update();
    assert!(app.st.update_rt.check_rx.is_none());
    app.st.settings.auto_update_check = true;

    // up to date: manual says so, automatic is silent
    std::env::set_var("FRAMESTEP_CURRENT_VERSION", "0.1.3");
    app.st.check_for_updates(true);
    wait(&mut app, |a| a.st.update_state == UpdateState::UpToDate);
    app.st.close_update_dialog();
    app.st.settings.last_update_check = 0;
    app.st.update_rt.startup_check_done = false;
    app.st.poll_update();
    wait(&mut app, |a| a.st.update_rt.check_rx.is_none());
    assert!(!app.st.update_dialog_open);

    // offline / rate limited: manual shows a friendly message, automatic stays silent
    std::env::set_var("FRAMESTEP_UPDATE_FEED", "http://127.0.0.1:9/latest");
    std::env::set_var("FRAMESTEP_CURRENT_VERSION", "0.1.2-test");
    app.st.check_for_updates(true);
    wait(&mut app, |a| matches!(a.st.update_state, UpdateState::CheckFailed(_)));
    app.st.close_update_dialog();
    app.st.settings.last_update_check = 0;
    app.st.update_rt.startup_check_done = false;
    app.st.poll_update();
    wait(&mut app, |a| a.st.update_rt.check_rx.is_none());
    assert!(!app.st.update_dialog_open && app.st.update_state == UpdateState::Idle, "automatic failures are silent");

    // the "Update now" download path: a bad checksum ends in a message, nothing is launched
    let bad = feed("0.1.3", Some("f".repeat(64)), true);
    std::env::set_var("FRAMESTEP_UPDATE_FEED", format!("{bad}/latest"));
    app.st.check_for_updates(true);
    wait(&mut app, |a| matches!(a.st.update_state, UpdateState::Available(_)));
    app.st.start_update_download();
    wait(&mut app, |a| matches!(a.st.update_state, UpdateState::DownloadFailed(_)));
    match &app.st.update_state {
        UpdateState::DownloadFailed(m) => assert!(m.contains("does not match") && m.contains("nothing was installed"), "{m}"),
        _ => unreachable!(),
    }
    assert!(!app.st.update_rt.close_requested, "no installer started, app keeps running");
    std::env::remove_var("FRAMESTEP_UPDATE_FEED");
    std::env::remove_var("FRAMESTEP_CURRENT_VERSION");
    let _ = std::fs::remove_dir_all(&cfg);
}
