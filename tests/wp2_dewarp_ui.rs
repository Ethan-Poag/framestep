//! WP-2: the Experimental tab's state machine: processing runs off the UI thread, reports
//! progress, can be cancelled, caches results, and exports labelled files.
use framestep::app::FrameStepApp;
use framestep::dewarp::RefMethod;
use std::time::{Duration, Instant};

fn app_with(video: &str) -> (FrameStepApp, std::path::PathBuf) {
    let d = std::env::temp_dir().join(format!("fs-wp2-ui-{}-{}", std::process::id(), video.replace('.', "_")));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let v = d.join(video);
    std::fs::copy(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata").join(video), &v).unwrap();
    let ctx = egui::Context::default();
    let mut app = FrameStepApp::new_for_test(&ctx, Some(v), Some(30));
    let t0 = Instant::now();
    while !(app.st.player.as_ref().unwrap().ready() && app.st.player.as_ref().unwrap().shown.is_some()) {
        app.st.player.as_mut().unwrap().tick();
        assert!(t0.elapsed().as_secs() < 30);
        std::thread::sleep(Duration::from_millis(5));
    }
    (app, d)
}

#[test]
fn ui_thread_stays_responsive_while_a_range_is_processed_and_cancel_works() {
    let (mut app, _d) = app_with("cfr30_gop12_bframes.mp4");
    app.st.dewarp.params.reference = RefMethod::IterativeRegisteredMean;
    app.st.dewarp.params.flow_max_dim = 480;
    app.st.dewarp_start_frames(30, 60);
    assert!(app.st.dewarp.busy());
    let (mut worst, mut ticks, mut last_done) = (0.0f64, 0, 0);
    let mut progress_steps = 0;
    let t0 = Instant::now();
    let mut now = 0.0;
    while app.st.dewarp.busy() {
        let t = Instant::now();
        now += 0.016;
        app.st.update_timers(now); // polls the worker like the real frame loop
        let dt = t.elapsed().as_secs_f64() * 1000.0;
        worst = worst.max(dt);
        ticks += 1;
        if let Some(j) = &app.st.dewarp.job {
            let d = j.progress.done.load(std::sync::atomic::Ordering::Relaxed);
            if d != last_done {
                progress_steps += 1;
                last_done = d;
            }
            if d >= 8 {
                app.st.dewarp_cancel();
            }
        }
        std::thread::sleep(Duration::from_millis(16));
        assert!(t0.elapsed().as_secs() < 120);
    }
    println!("UI RESPONSIVENESS: {ticks} UI ticks while processing, worst tick {worst:.2} ms; progress advanced in {progress_steps} steps; cancelled after ~{last_done} frames: '{}'", app.st.dewarp.status);
    assert!(worst < 25.0, "UI-thread work per tick stays small (worst {worst:.1} ms)");
    assert!(progress_steps >= 3, "progress updates arrive");
    assert!(app.st.dewarp.status.contains("Cancelled"), "{}", app.st.dewarp.status);
    let cached = app.st.dewarp.cache.lock().unwrap().len();
    assert!(cached >= 8 && cached < 31, "partial results kept: {cached}");
}

#[test]
fn export_writes_labelled_files_and_a_project_log_and_never_touches_the_video() {
    let (mut app, d) = app_with("cfr30_gop12_bframes.mp4");
    let video = d.join("cfr30_gop12_bframes.mp4");
    let before = std::fs::read(&video).unwrap();
    app.st.dewarp.params.window = 5;
    app.st.dewarp.params.reference = RefMethod::TemporalMedian;
    app.st.dewarp.params.flow_max_dim = 160;
    let cur = app.st.player.as_ref().unwrap().display_frame();
    app.st.dewarp_start_frames(cur, cur);
    let t0 = Instant::now();
    let mut now = 0.0;
    while app.st.dewarp.busy() {
        now += 0.016;
        app.st.update_timers(now);
        std::thread::sleep(Duration::from_millis(10));
        assert!(t0.elapsed().as_secs() < 60);
    }
    assert!(app.st.dewarp_current_result().is_some());
    app.st.dewarp_export_current();
    let dir = d.join(".framestep/exports");
    let names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    println!("EXPORT FILES: {names:?}");
    for ext in [".png", ".flow.png", ".field.npy", ".compare.png", ".json"] {
        assert!(names.iter().any(|n| n.contains("dewarp-experimental") && n.ends_with(ext)), "missing {ext}: {names:?}");
    }
    let png = dir.join(names.iter().find(|n| n.ends_with("_dewarp-experimental.png")).unwrap());
    let bytes = std::fs::read(&png).unwrap();
    let dec = png::Decoder::new(std::io::Cursor::new(&bytes));
    let reader = dec.read_info().unwrap();
    let texts: Vec<(String, String)> = reader.info().uncompressed_latin1_text.iter().map(|t| (t.keyword.clone(), t.text.clone())).collect();
    assert!(texts.iter().any(|(k, v)| k == "FrameStep.Processed" && v.starts_with("YES")), "{texts:?}");
    assert!(texts.iter().any(|(k, v)| k == "FrameStep.Label" && v.contains("Processed - experimental")));
    let side = std::fs::read_to_string(dir.join(names.iter().find(|n| n.ends_with(".json")).unwrap())).unwrap();
    for key in ["window", "reference", "iterations", "strength", "roi", "interp", "algorithm_version", "timestamp_utc", "source_file", "frame\""] {
        assert!(side.contains(key), "sidecar lacks {key}");
    }
    let log = std::fs::read_to_string(d.join(".framestep/dewarp/cfr30_gop12_bframes_mp4.json").to_str().map(std::path::PathBuf::from).unwrap()).or_else(|_| {
        let p = std::fs::read_dir(d.join(".framestep/dewarp")).unwrap().next().unwrap().unwrap().path();
        std::fs::read_to_string(p)
    }).unwrap();
    assert!(log.contains("frame-export") && log.contains("Processed - experimental"));
    assert_eq!(std::fs::read(&video).unwrap(), before, "original video untouched");
}
