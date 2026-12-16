//! Headless frame-accuracy verification.
//!
//! Every test video has a frame counter burned into its pixels (see scripts/make_testdata.sh).
//! The ground truth is the full sequential decode done by the `ffmpeg` command line tool
//! (`-fps_mode passthrough`, RGBA). For each frame the app's decoder returns we compute the
//! mean absolute pixel difference against ground-truth frame `n` and against its neighbours and
//! require that `n` is (a) nearly identical and (b) strictly the best match. That checks the
//! *picture*, not just an index variable. Run: `cargo test --release --test frame_accuracy`.

use framestep::media::decoder::FrameDecoder;
use std::path::{Path, PathBuf};
use std::process::Command;

fn testdata_dir() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = root.join("testdata");
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if !dir.join("vfr_gaps.mkv").exists() {
            let st = Command::new("bash")
                .arg(root.join("scripts/make_testdata.sh"))
                .arg(&dir)
                .status()
                .expect("run make_testdata.sh");
            assert!(st.success(), "test data generation failed");
        }
    });
    dir
}

/// All frames as RGBA from the ffmpeg CLI. The result is cached in `testdata/refs/` so the same
/// test binary can run where no `ffmpeg` executable exists (the Windows build under wine).
fn reference_frames(path: &Path, w: u32, h: u32) -> Vec<Vec<u8>> {
    let cache = testdata_dir().join("refs").join(format!("{}.rgba", path.file_name().unwrap().to_string_lossy()));
    let sz = (w * h * 4) as usize;
    let data = if cache.exists() {
        std::fs::read(&cache).unwrap()
    } else {
        let out = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(path)
            .args(["-map", "0:v:0", "-fps_mode", "passthrough", "-pix_fmt", "rgba", "-f", "rawvideo", "-"])
            .output()
            .expect("run ffmpeg");
        assert!(out.status.success(), "ffmpeg failed: {}", String::from_utf8_lossy(&out.stderr));
        std::fs::create_dir_all(cache.parent().unwrap()).unwrap();
        std::fs::write(&cache, &out.stdout).unwrap();
        out.stdout
    };
    assert_eq!(data.len() % sz, 0);
    data.chunks(sz).map(|c| c.to_vec()).collect()
}

fn mad(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let mut sum = 0u64;
    for (x, y) in a.chunks(4).zip(b.chunks(4)) {
        for c in 0..3 {
            sum += (x[c] as i32 - y[c] as i32).unsigned_abs() as u64;
        }
    }
    sum as f64 / (a.len() / 4 * 3) as f64
}

struct Checker {
    dec: FrameDecoder,
    refs: Vec<Vec<u8>>,
    checked: usize,
}

impl Checker {
    fn new(name: &str) -> Self {
        let path = testdata_dir().join(name);
        let dec = FrameDecoder::open(&path).unwrap_or_else(|e| panic!("open {name}: {e}"));
        let refs = reference_frames(&path, dec.info.width, dec.info.height);
        assert_eq!(
            dec.frame_count(),
            refs.len(),
            "{name}: frame count from packet index ({}) != ffmpeg decode ({})",
            dec.frame_count(),
            refs.len()
        );
        Self { dec, refs, checked: 0 }
    }

    fn check(&mut self, n: usize) {
        let f = self.dec.frame(n).unwrap_or_else(|e| panic!("frame {n}: {e}"));
        assert_eq!(f.index, n);
        let d = mad(&f.rgba, &self.refs[n]);
        assert!(d < 1.0, "frame {n}: decoded picture differs from ground truth (MAD {d:.3})");
        for m in [n.wrapping_sub(1), n + 1] {
            if m < self.refs.len() {
                let dm = mad(&f.rgba, &self.refs[m]);
                assert!(d < dm, "frame {n}: matches neighbour {m} as well or better ({d:.3} vs {dm:.3})");
            }
        }
        self.checked += 1;
    }
}

fn run_suite(name: &str) {
    let mut c = Checker::new(name);
    let count = c.refs.len();
    assert!(count > 100, "{name}: expected >100 frames, got {count}");

    // 1. Sequential forward (playback / repeated "step forward").
    for n in 0..count {
        c.check(n);
    }
    // 2. Sequential backward from the end (repeated "step back"), crossing every GOP boundary.
    for n in (0..count).rev() {
        c.check(n);
    }
    // 3. Around every keyframe: land just before, on, just after, then walk back across it.
    let keys: Vec<usize> = c.dec.index.keys.iter().map(|k| k.frame).collect();
    assert!(keys.len() >= 2 || name.contains("longgop"), "{name}: expected several GOPs");
    for &k in &keys {
        let lo = k.saturating_sub(2);
        let hi = (k + 2).min(count - 1);
        for n in lo..=hi {
            c.check(n);
        }
        for n in (lo..=hi).rev() {
            c.check(n);
        }
        // fresh jump to k-1 then forward over the boundary
        if k > 0 {
            c.check(k - 1);
            c.check(k);
            c.check(k + 1);
        }
    }
    // 4. Pseudo-random access (scrubbing).
    let mut x: u64 = 0x2545F4914F6CDD1D;
    for _ in 0..250 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        c.check((x % count as u64) as usize);
    }
    // 5. Step forward 1, back 1, back 1, forward 1 ... alternating (jitter) in the middle.
    let mid = count / 2;
    for i in 0..40 {
        c.check(mid + (i % 3));
        c.check(mid + (i % 3) - 1);
    }
    // 6. Last and first frame explicitly.
    c.check(count - 1);
    c.check(0);
    println!("{name}: {count} frames, {} keyframes, {} frame checks passed", keys.len(), c.checked);
}

macro_rules! suite {
    ($fn:ident, $file:expr) => {
        #[test]
        fn $fn() {
            run_suite($file);
        }
    };
}

suite!(h264_30fps_gop12_bframes, "cfr30_gop12_bframes.mp4");
suite!(h264_2997fps_open_gop, "ntsc2997_opengop.mp4");
suite!(h264_30fps_long_gop, "cfr30_longgop.mp4");
suite!(hevc_25fps_mkv, "cfr25_hevc.mkv");
suite!(vp9_24fps_webm, "cfr24_vp9.webm");
suite!(mpeg4_30fps_avi, "cfr30_mpeg4.avi");
suite!(h264_vfr_with_gaps_mkv, "vfr_gaps.mkv");

#[test]
fn frame_in_second_matches_ground_truth_2997() {
    // For the 29.97 file the frame index within the second must restart at 0 exactly when the
    // presentation time crosses a whole second, and the burned-in frame number must agree.
    let path = testdata_dir().join("ntsc2997_opengop.mp4");
    let dec = FrameDecoder::open(&path).unwrap();
    let t = &dec.index.table;
    // Independent ground truth from ffprobe: pts_time of every frame.
    let Ok(out) = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "frame=pts_time", "-of", "csv=p=0"])
        .arg(&path)
        .output()
    else {
        eprintln!("SKIPPED: ffprobe not available");
        return;
    };
    let times: Vec<f64> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.trim().trim_end_matches(',').parse().ok())
        .collect();
    assert_eq!(times.len(), t.len());
    let mut sorted = times.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let t0 = sorted[0];
    let mut in_sec = 0usize;
    let mut last_sec = -1i64;
    for (n, tm) in sorted.iter().enumerate() {
        let sec = ((tm - t0) + 1e-9).floor() as i64;
        in_sec = if sec == last_sec { in_sec + 1 } else { 0 };
        last_sec = sec;
        assert_eq!(t.second_of(n), sec, "second of frame {n}");
        assert_eq!(t.frame_in_second(n), in_sec, "frame-in-second of frame {n}");
    }
}

/// Negative control: proves the comparison can tell neighbouring frames apart, i.e. an
/// off-by-one in the decoder would be caught by `run_suite`.
#[test]
fn comparison_detects_off_by_one() {
    let mut c = Checker::new("cfr30_gop12_bframes.mp4");
    for n in [1usize, 12, 13, 50, 100] {
        let f = c.dec.frame(n).unwrap();
        let same = mad(&f.rgba, &c.refs[n]);
        let next = mad(&f.rgba, &c.refs[n + 1]);
        let prev = mad(&f.rgba, &c.refs[n - 1]);
        assert!(same < 1.0 && next > 3.0 && prev > 3.0, "n={n}: same {same:.2} next {next:.2} prev {prev:.2}");
    }
}
