//! Pure time / frame-index math. No FFmpeg types here so it is trivially unit-testable.
//!
//! A video is described by a [`FrameTable`]: the sorted presentation timestamps (in stream
//! time-base ticks) of every frame. The *frame number* `n` used everywhere in the app is the
//! rank of a frame in presentation (PTS) order, starting at 0. Frame 0 defines time zero.

/// Seconds per tick = `num / den`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeBase {
    pub num: i64,
    pub den: i64,
}

impl TimeBase {
    pub fn new(num: i64, den: i64) -> Self {
        assert!(num > 0 && den > 0, "invalid time base {num}/{den}");
        Self { num, den }
    }
    pub fn ticks_to_secs(&self, ticks: i64) -> f64 {
        ticks as f64 * self.num as f64 / self.den as f64
    }
    /// Floor of the number of whole seconds in `ticks` (exact integer math; negative-safe).
    pub fn whole_seconds(&self, ticks: i64) -> i64 {
        let n = ticks as i128 * self.num as i128;
        n.div_euclid(self.den as i128) as i64
    }
    /// Seconds -> ticks (rounded down, with a tiny epsilon so exact boundaries stay exact).
    pub fn secs_to_ticks(&self, secs: f64) -> i64 {
        (secs * self.den as f64 / self.num as f64 + 1e-6).floor() as i64
    }
}

#[derive(Clone, Debug)]
pub struct FrameTable {
    pub tb: TimeBase,
    /// Presentation timestamps, strictly increasing. `pts[0]` is time zero.
    pub pts: Vec<i64>,
}

impl FrameTable {
    /// Build from unsorted timestamps (decode order). Duplicates are removed.
    pub fn from_unsorted(tb: TimeBase, mut pts: Vec<i64>) -> Self {
        pts.sort_unstable();
        pts.dedup();
        Self { tb, pts }
    }

    pub fn len(&self) -> usize {
        self.pts.len()
    }
    pub fn is_empty(&self) -> bool {
        self.pts.is_empty()
    }
    pub fn origin(&self) -> i64 {
        self.pts.first().copied().unwrap_or(0)
    }

    /// Presentation time of frame `n` in seconds from the first frame.
    pub fn time_secs(&self, n: usize) -> f64 {
        self.tb.ticks_to_secs(self.pts[n] - self.origin())
    }

    /// Duration covering all frames (last frame start + one average frame interval).
    pub fn duration_secs(&self) -> f64 {
        if self.pts.len() < 2 {
            return 0.0;
        }
        let last = self.time_secs(self.pts.len() - 1);
        last + last / (self.pts.len() - 1) as f64
    }

    pub fn avg_fps(&self) -> f64 {
        if self.pts.len() < 2 {
            return 0.0;
        }
        (self.pts.len() - 1) as f64 / self.time_secs(self.pts.len() - 1)
    }

    /// Frame number whose presentation interval contains `secs` (clamped to valid range):
    /// the last frame with `time <= secs`.
    pub fn frame_at_time(&self, secs: f64) -> usize {
        if self.pts.is_empty() {
            return 0;
        }
        let ticks = self.origin() + self.tb.secs_to_ticks(secs.max(0.0));
        self.pts.partition_point(|&p| p <= ticks).saturating_sub(1)
    }

    /// Whole second (from time zero) that frame `n` belongs to.
    pub fn second_of(&self, n: usize) -> i64 {
        self.tb.whole_seconds(self.pts[n] - self.origin())
    }

    /// First frame number that belongs to whole second `sec`.
    pub fn first_frame_of_second(&self, sec: i64) -> usize {
        let o = self.origin();
        self.pts
            .partition_point(|&p| self.tb.whole_seconds(p - o) < sec)
    }

    /// Index of frame `n` *within its second*: 0 for the first frame displayed in that second,
    /// 1 for the next, ... For constant frame rates this is in `0..ceil(fps)`.
    /// This is the number stamped on screenshots ("5m32s  frame25").
    pub fn frame_in_second(&self, n: usize) -> usize {
        n - self.first_frame_of_second(self.second_of(n))
    }

    /// Frame number for an exact pts value, if present.
    pub fn index_of_pts(&self, pts: i64) -> Option<usize> {
        self.pts.binary_search(&pts).ok()
    }
}

/// "5m32s" style (hours only when needed: "1h05m32s").
pub fn format_stamp_time(whole_secs: i64) -> String {
    let s = whole_secs.max(0);
    let (h, m, sec) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}h{m:02}m{sec:02}s")
    } else if m > 0 {
        format!("{m}m{sec:02}s")
    } else {
        format!("{sec}s")
    }
}

/// "m:ss" / "h:mm:ss" (rounded to whole seconds) for lists.
pub fn format_duration_short(secs: f64) -> String {
    let s = secs.max(0.0).round() as i64;
    let (h, m, sec) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{sec:02}") } else { format!("{m}:{sec:02}") }
}

/// "m:ss.mmm" / "h:mm:ss.mmm" for the transport readout.
pub fn format_clock(secs: f64) -> String {
    let secs = secs.max(0.0);
    let total_ms = (secs * 1000.0).round() as i64;
    let (ms, s) = (total_ms % 1000, total_ms / 1000);
    let (h, m, sec) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}.{ms:03}")
    } else {
        format!("{m}:{sec:02}.{ms:03}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfr(num: i64, den: i64, tb: TimeBase, frames: usize) -> FrameTable {
        // frame k at k*den/num seconds, expressed in ticks of tb (rounded like a muxer would)
        let pts = (0..frames as i64)
            .map(|k| (k as i128 * den as i128 * tb.den as i128 / (num as i128 * tb.num as i128)) as i64)
            .collect();
        FrameTable::from_unsorted(tb, pts)
    }

    #[test]
    fn cfr30_frame_in_second() {
        let t = cfr(30, 1, TimeBase::new(1, 15360), 300);
        assert_eq!(t.len(), 300);
        assert_eq!(t.second_of(0), 0);
        assert_eq!(t.frame_in_second(0), 0);
        assert_eq!(t.frame_in_second(29), 29);
        assert_eq!(t.second_of(30), 1);
        assert_eq!(t.frame_in_second(30), 0);
        assert_eq!(t.frame_in_second(150), 0);
        assert_eq!(t.second_of(150), 5);
        assert_eq!(t.frame_in_second(179), 29);
        assert_eq!(t.first_frame_of_second(5), 150);
    }

    #[test]
    fn ntsc_2997_second_boundaries() {
        // 30000/1001 fps with time base 1/30000: frame k at k*1001 ticks.
        let tb = TimeBase::new(1, 30000);
        let pts: Vec<i64> = (0..600).map(|k| k * 1001).collect();
        let t = FrameTable::from_unsorted(tb, pts);
        // frame 29 at 0.9676 s (second 0), frame 30 at 1.001 s (second 1)
        assert_eq!(t.second_of(29), 0);
        assert_eq!(t.frame_in_second(29), 29);
        assert_eq!(t.second_of(30), 1);
        assert_eq!(t.frame_in_second(30), 0);
        // never exceeds ceil(fps)-1 = 29
        for n in 0..t.len() {
            assert!(t.frame_in_second(n) <= 29, "frame {n}");
        }
        // every second is covered, frame-in-second counts up without gaps
        for n in 1..t.len() {
            if t.second_of(n) == t.second_of(n - 1) {
                assert_eq!(t.frame_in_second(n), t.frame_in_second(n - 1) + 1);
            } else {
                assert_eq!(t.frame_in_second(n), 0);
            }
        }
    }

    #[test]
    fn exact_boundary_is_exact_integer_math() {
        // 25 fps, tb 1/90000: frame 25 is exactly at 1.000 s.
        let tb = TimeBase::new(1, 90000);
        let t = FrameTable::from_unsorted(tb, (0..100).map(|k| k * 3600).collect());
        assert_eq!(t.second_of(24), 0);
        assert_eq!(t.second_of(25), 1);
        assert_eq!(t.frame_in_second(25), 0);
        assert_eq!(t.frame_in_second(99), 24);
    }

    #[test]
    fn nonzero_origin_and_unsorted_input() {
        let tb = TimeBase::new(1, 1000);
        // first frame at 2000 ms (container offset), 10 fps; supply in decode order (B-frames)
        let t = FrameTable::from_unsorted(tb, vec![2000, 2200, 2100, 2300, 2400, 3000, 2500, 2900, 2600, 2700, 2800, 2800]);
        assert_eq!(t.len(), 11); // duplicate 2800 removed
        assert_eq!(t.origin(), 2000);
        assert_eq!(t.time_secs(0), 0.0);
        assert!((t.time_secs(10) - 1.0).abs() < 1e-9);
        assert_eq!(t.second_of(10), 1);
        assert_eq!(t.frame_in_second(10), 0);
        assert_eq!(t.frame_in_second(9), 9);
    }

    #[test]
    fn vfr_rank_within_second() {
        let tb = TimeBase::new(1, 1000);
        // irregular timestamps
        let t = FrameTable::from_unsorted(tb, vec![0, 100, 700, 1000, 1010, 1900, 2500, 2600]);
        let got: Vec<(i64, usize)> = (0..t.len()).map(|n| (t.second_of(n), t.frame_in_second(n))).collect();
        assert_eq!(got, vec![(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2), (2, 0), (2, 1)]);
    }

    #[test]
    fn frame_at_time_lookup() {
        let tb = TimeBase::new(1, 30000);
        let t = FrameTable::from_unsorted(tb, (0..300).map(|k| k * 1001).collect());
        assert_eq!(t.frame_at_time(0.0), 0);
        assert_eq!(t.frame_at_time(-1.0), 0);
        assert_eq!(t.frame_at_time(0.0333), 0); // just before frame 1 (0.03337)
        assert_eq!(t.frame_at_time(0.0334), 1);
        assert_eq!(t.frame_at_time(1000.0), 299); // clamped
        for n in 0..t.len() {
            assert_eq!(t.frame_at_time(t.time_secs(n)), n, "roundtrip {n}");
        }
    }

    #[test]
    fn negative_start_is_handled() {
        let tb = TimeBase::new(1, 1000);
        let t = FrameTable::from_unsorted(tb, vec![-100, 0, 100, 900, 1000]);
        assert_eq!(t.origin(), -100);
        assert_eq!(t.second_of(3), 1); // 1.0 s after origin
        assert_eq!(t.tb.whole_seconds(-1), -1);
    }

    #[test]
    fn index_of_pts_exact() {
        let t = FrameTable::from_unsorted(TimeBase::new(1, 100), vec![5, 10, 15]);
        assert_eq!(t.index_of_pts(10), Some(1));
        assert_eq!(t.index_of_pts(11), None);
    }

    #[test]
    fn stamp_and_clock_formatting() {
        assert_eq!(format_stamp_time(332), "5m32s");
        assert_eq!(format_stamp_time(5), "5s");
        assert_eq!(format_stamp_time(65), "1m05s");
        assert_eq!(format_stamp_time(3723), "1h02m03s");
        assert_eq!(format_duration_short(332.4), "5:32");
        assert_eq!(format_duration_short(3723.0), "1:02:03");
        assert_eq!(format_clock(332.5), "5:32.500");
        assert_eq!(format_clock(3723.004), "1:02:03.004");
    }

    #[test]
    fn duration_and_fps() {
        let t = cfr(30, 1, TimeBase::new(1, 30), 90);
        assert!((t.avg_fps() - 30.0).abs() < 1e-9);
        assert!((t.duration_secs() - 3.0).abs() < 1e-6);
    }
}
