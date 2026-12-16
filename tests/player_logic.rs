//! Headless tests of the UI-facing `Player` (no window): stepping, clamping, scrubbing and
//! real-time playback driven through the same code paths the app uses.

use framestep::player::Player;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn video() -> PathBuf {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let p = root.join("testdata/cfr30_gop12_bframes.mp4");
    if !p.exists() {
        assert!(std::process::Command::new("bash").arg(root.join("scripts/make_testdata.sh")).status().unwrap().success());
    }
    p
}

fn wait_until(p: &mut Player, what: &str, mut cond: impl FnMut(&Player) -> bool) {
    let t0 = Instant::now();
    loop {
        p.tick();
        if cond(p) {
            return;
        }
        assert!(t0.elapsed() < Duration::from_secs(20), "timeout waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn open() -> Player {
    let ctx = egui::Context::default();
    let mut p = Player::open(&ctx, video());
    wait_until(&mut p, "open", |p| p.ready() && p.shown.is_some());
    p
}

#[test]
fn step_forward_and_back_shows_exact_frames() {
    let mut p = open();
    assert_eq!(p.frame_count(), 180);
    assert_eq!(p.display_frame(), 0);
    // forward across the first GOP boundary (GOP = 12) and further
    for n in 1..=30usize {
        p.step(1);
        wait_until(&mut p, "step fwd", |p| p.display_frame() == n);
        assert_eq!(p.shown.as_ref().unwrap().index, n);
    }
    // then back across it
    for n in (0..30usize).rev() {
        p.step(-1);
        wait_until(&mut p, "step back", |p| p.display_frame() == n);
    }
    // clamp at the start
    p.step(-1);
    wait_until(&mut p, "clamp", |p| p.display_frame() == 0);
    assert_eq!(p.cur, 0);
    // clamp at the end
    p.goto_frame(10_000);
    wait_until(&mut p, "end", |p| p.display_frame() == 179);
    p.step(1);
    assert_eq!(p.cur, 179);
    p.step(-10);
    wait_until(&mut p, "-10", |p| p.display_frame() == 169);
    assert_eq!(p.stamp_readout(), "5s  frame19");
}

#[test]
fn scrub_jumps_land_on_requested_frames() {
    let mut p = open();
    p.begin_scrub();
    for n in [100usize, 37, 38, 120, 11, 12, 13, 179, 0] {
        p.goto_frame(n);
        wait_until(&mut p, "scrub", |p| p.display_frame() == n);
    }
    p.end_scrub();
    assert!(!p.is_playing());
}

#[test]
fn playback_advances_in_real_time_and_stops_at_end() {
    let mut p = open();
    p.set_audio_enabled(false);
    p.set_speed(2.0);
    p.play();
    let t0 = Instant::now();
    let mut last = 0usize;
    while p.is_playing() && t0.elapsed() < Duration::from_secs(10) {
        p.tick();
        let f = p.display_frame();
        assert!(f >= last, "playback went backwards: {last} -> {f}");
        last = f;
        std::thread::sleep(Duration::from_millis(3));
    }
    let el = t0.elapsed().as_secs_f64();
    assert!(!p.is_playing(), "did not stop at the end");
    // 6 s of video at 2x ~ 3 s wall time
    assert!(el > 2.4 && el < 4.5, "elapsed {el:.2}s");
    wait_until(&mut p, "last frame", |p| p.display_frame() == 179);
}
