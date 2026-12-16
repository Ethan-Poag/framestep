//! WP-2: background job, cache, processed video copy (labelled, never touches the source).
use framestep::dewarp::job::{spawn_frames, spawn_video, Job, Msg, ResultCache, SharedCache};
use framestep::dewarp::video::{Container, VideoCodec, VideoOpts};
use framestep::dewarp::{Interp, Params, RefMethod};
use framestep::media::decoder::FrameDecoder;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn work(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("fs-wp2-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn sha(p: &Path) -> String {
    format!("{:x}", Sha256::digest(std::fs::read(p).unwrap()))
}

fn quick() -> Params {
    Params { window: 5, reference: RefMethod::TemporalMedian, flow_max_dim: 160, ..Params::default() }
}

fn cache() -> SharedCache {
    Arc::new(Mutex::new(ResultCache::default()))
}

fn wait_video(job: &mut Job) -> Result<PathBuf, String> {
    loop {
        match job.rx.recv_timeout(std::time::Duration::from_secs(120)).expect("job timed out") {
            Msg::VideoDone { result, .. } => {
                job.join();
                return result;
            }
            _ => {}
        }
    }
}

fn copy_src(tag: &str, name: &str) -> (PathBuf, PathBuf) {
    let d = work(tag);
    let src = d.join(name);
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata").join(name), &src).unwrap();
    (d, src)
}

fn tags(p: &Path) -> (Option<String>, Option<String>, bool) {
    framestep::media::init();
    let ic = ffmpeg_next::format::input(&p).unwrap();
    let md = ic.metadata();
    let title = md.get("title").map(|s| s.to_string());
    let comment = md.get("comment").map(|s| s.to_string());
    let audio = ic.streams().best(ffmpeg_next::media::Type::Audio).is_some();
    (title, comment, audio)
}

#[test]
fn processed_copy_is_separate_labelled_and_the_source_is_untouched() {
    let (d, src) = copy_src("h264", "cfr30_gop12_bframes.mp4");
    let before = sha(&src);
    let c = cache();
    let mut job = spawn_video(None, src.clone(), 10, 21, quick(), VideoOpts::default(), d.join(".framestep/exports"), c.clone());
    let out = wait_video(&mut job).expect("video export");
    assert!(out.to_string_lossy().ends_with("cfr30_gop12_bframes.dewarp-experimental.mp4"), "{}", out.display());
    assert_ne!(out.canonicalize().unwrap(), src.canonicalize().unwrap());
    assert_eq!(sha(&src), before, "source bytes unchanged");
    let (title, comment, audio) = tags(&out);
    println!("VIDEO: {} ({} bytes) title={:?} audio={audio}", out.display(), std::fs::metadata(&out).unwrap().len(), title);
    assert_eq!(title.as_deref(), Some("FrameStep experimental geometric dewarp - processed, not original"));
    assert!(comment.unwrap().contains("source: cfr30_gop12_bframes.mp4"));
    assert!(audio, "audio stream copied");
    let mut dec = FrameDecoder::open(&out).unwrap();
    assert_eq!(dec.frame_count(), 12);
    assert_eq!((dec.info.width, dec.info.height), (480, 270));
    // watermark burned into the bottom-right area: differs from the dewarped frame there
    let f0 = dec.frame(0).unwrap();
    let r0 = c.lock().unwrap().get(&src.display().to_string(), 10, &quick().sanitized()).expect("cached result");
    let (w, h) = (480usize, 270usize);
    let mut diff_corner = 0u64;
    let mut diff_rest = 0u64;
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let dd: i32 = (0..3).map(|k| (f0.rgba[i + k] as i32 - r0.corrected.as_raw()[i + k] as i32).abs()).sum();
            if y > h - 24 && x > w / 4 { diff_corner += dd as u64 } else if y < h / 2 { diff_rest += dd as u64 }
        }
    }
    assert!(diff_corner > 10 * diff_rest.max(1) / 4, "watermark visible in the corner (corner {diff_corner}, top {diff_rest})");
    // a second export must not overwrite the first
    let first_hash = sha(&out);
    let mut job = spawn_video(None, src.clone(), 10, 13, quick(), VideoOpts::default(), d.join(".framestep/exports"), c);
    let out2 = wait_video(&mut job).unwrap();
    assert_ne!(out2, out);
    assert!(out2.to_string_lossy().contains("dewarp-experimental-2"));
    assert_eq!(sha(&out), first_hash);
    assert_eq!(sha(&src), before);
}

#[test]
fn export_next_to_the_video_with_the_source_name_as_target_still_never_overwrites() {
    // The processed copy is written into the SAME folder; the guard keeps the source safe.
    let (d, src) = copy_src("same", "cfr30_mpeg4.avi");
    let before = sha(&src);
    let mut job = spawn_video(None, src.clone(), 0, 5, quick(), VideoOpts::default(), d.clone(), cache());
    let out = wait_video(&mut job).expect("video export (avi/vorbis source -> mkv)");
    assert!(out.to_string_lossy().ends_with(".dewarp-experimental.mkv"), "vorbis audio cannot go into mp4 -> mkv: {}", out.display());
    assert!(tags(&out).2, "vorbis audio stream-copied");
    assert_eq!(sha(&src), before);
}

#[test]
fn lossless_ffv1_copy_matches_the_processed_frames_exactly_and_vfr_is_handled() {
    let (d, src) = copy_src("ffv1", "vfr_gaps.mkv");
    let c = cache();
    let opts = VideoOpts { codec: VideoCodec::Ffv1Lossless, container: Container::Auto, watermark: false, copy_audio: true };
    let mut job = spawn_video(None, src.clone(), 3, 8, Params { interp: Interp::Bilinear, ..quick() }, opts, d.join("out"), c.clone());
    let out = wait_video(&mut job).expect("ffv1 export");
    assert!(out.to_string_lossy().ends_with(".dewarp-experimental.mkv"));
    let mut dec = FrameDecoder::open(&out).unwrap();
    assert_eq!(dec.frame_count(), 6);
    let p = Params { interp: Interp::Bilinear, ..quick() }.sanitized();
    for (i, n) in (3..=8).enumerate() {
        let r = c.lock().unwrap().get(&src.display().to_string(), n, &p).unwrap();
        let f = dec.frame(i).unwrap();
        assert_eq!(f.rgba, r.corrected.as_raw().as_slice(), "frame {n} lossless round trip");
    }
}

#[test]
fn cancel_stops_the_worker_and_removes_the_partial_file() {
    let (d, src) = copy_src("cancel", "cfr30_longgop.mp4");
    let before = sha(&src);
    let mut job = spawn_video(None, src.clone(), 0, 150, quick(), VideoOpts::default(), d.join("out"), cache());
    // wait until some progress was made, then cancel
    let t0 = std::time::Instant::now();
    while job.progress.done.load(std::sync::atomic::Ordering::SeqCst) < 3 {
        assert!(t0.elapsed().as_secs() < 60, "no progress");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    job.cancel();
    let t1 = std::time::Instant::now();
    let r = wait_video(&mut job);
    println!("CANCEL: worker stopped {:?} after cancel; result {:?}", t1.elapsed(), r.as_ref().err());
    assert!(r.is_err());
    assert!(t1.elapsed().as_secs() < 10, "cancel is prompt");
    let left: Vec<_> = std::fs::read_dir(d.join("out")).unwrap().collect();
    assert!(left.is_empty(), "partial output removed");
    assert_eq!(sha(&src), before);
}

#[test]
fn frame_job_reports_progress_fills_the_cache_and_cached_frames_are_instant() {
    let (_d, src) = copy_src("frames", "cfr30_gop12_bframes.mp4");
    let c = cache();
    let frames: Vec<usize> = (20..28).collect();
    let mut job = spawn_frames(None, src.clone(), frames.clone(), quick(), c.clone());
    let mut seen = vec![];
    loop {
        match job.rx.recv_timeout(std::time::Duration::from_secs(120)).unwrap() {
            Msg::Frame(n) => seen.push(n),
            Msg::FramesDone { cancelled, error, processed, millis } => {
                println!("FRAMES: processed {processed} frames in {millis:.0} ms ({:.0} ms/frame, 480x270)", millis / processed.max(1) as f64);
                assert!(!cancelled && error.is_none());
                assert_eq!(processed, 8);
                break;
            }
            _ => {}
        }
    }
    job.join();
    assert_eq!(seen, frames, "progress messages in order");
    assert_eq!(c.lock().unwrap().frames(&src.display().to_string(), &quick().sanitized()), frames);
    let mut job = spawn_frames(None, src.clone(), frames.clone(), quick(), c.clone());
    let t = std::time::Instant::now();
    loop {
        if let Msg::FramesDone { processed, .. } = job.rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap() {
            assert_eq!(processed, 0, "nothing recomputed");
            break;
        }
    }
    println!("CACHE: re-requesting 8 cached frames took {:?} (incl. opening the decoder)", t.elapsed());
}
