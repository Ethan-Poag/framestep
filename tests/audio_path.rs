//! Exercises the audio decode thread + cpal callback + audio clock. Skips (with a message)
//! when the machine has no audio output device. To run it on a headless box use an ALSA null
//! sink: see docs/M1_VERIFICATION.md.

use framestep::media::audio::AudioEngine;
use std::time::{Duration, Instant};

#[test]
fn audio_clock_advances_with_decoded_samples() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let p = root.join("testdata/cfr30_gop12_bframes.mp4");
    if !p.exists() {
        assert!(std::process::Command::new("bash").arg(root.join("scripts/make_testdata.sh")).status().unwrap().success());
    }
    let mut a = match AudioEngine::open(&p) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("SKIPPED (no audio device): {e}");
            return;
        }
    };
    a.start(2.0);
    let t0 = Instant::now();
    let mut first = None;
    while t0.elapsed() < Duration::from_secs(2) {
        if let Some(pos) = a.position() {
            first.get_or_insert((pos, Instant::now()));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let (p0, _) = first.expect("audio never started");
    let p1 = a.position().expect("position");
    let elapsed = t0.elapsed().as_secs_f64();
    println!("audio start pos {p0:.3}, end pos {p1:.3}, wall {elapsed:.3}");
    // Starting at 2.0 s the first consumed sample must be at >= 2.0 s (seek + trim works).
    assert!(p0 >= 2.0 && p0 < 6.1, "start position {p0}");
    // Clip is 6 s long. A real (paced) device has played ~elapsed seconds; an unpaced null sink
    // drains everything up to the end of the clip. Either way: never beyond the clip end and
    // never lagging far behind real time.
    assert!(p1 <= 6.1, "audio clock ran past the end of the clip: {p1}");
    assert!(p1 >= (2.0 + elapsed - 0.6).min(5.9), "audio clock {p1:.3} lags wall time {elapsed:.3}");
    a.stop();
    assert!(a.position().is_none());
    // restart elsewhere
    a.start(0.5);
    std::thread::sleep(Duration::from_millis(600));
    let q = a.position().expect("restarted");
    assert!(q >= 0.5 && q <= 6.1, "restart position {q}");
}
