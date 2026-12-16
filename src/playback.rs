//! Playback clock: media time derived from the wall clock, speed and play state, with a hook
//! to slave it to the audio device clock.

use std::time::Instant;

pub const SPEEDS: &[f64] = &[0.1, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];

#[derive(Debug)]
pub struct PlaybackClock {
    base_media: f64,
    base_instant: Instant,
    pub speed: f64,
    pub playing: bool,
}

impl Default for PlaybackClock {
    fn default() -> Self {
        Self { base_media: 0.0, base_instant: Instant::now(), speed: 1.0, playing: false }
    }
}

impl PlaybackClock {
    /// Current media time in seconds (not clamped).
    pub fn now(&self) -> f64 {
        if self.playing {
            self.base_media + self.base_instant.elapsed().as_secs_f64() * self.speed
        } else {
            self.base_media
        }
    }
    pub fn set_time(&mut self, t: f64) {
        self.base_media = t;
        self.base_instant = Instant::now();
    }
    pub fn play(&mut self) {
        if !self.playing {
            self.set_time(self.base_media);
            self.playing = true;
        }
    }
    pub fn pause(&mut self) {
        if self.playing {
            self.base_media = self.now();
            self.playing = false;
        }
    }
    pub fn set_speed(&mut self, speed: f64) {
        let t = self.now();
        self.set_time(t);
        self.speed = speed;
    }
    /// Slave to an external clock (audio). Only re-bases if drift exceeds `tolerance` seconds,
    /// so small jitter does not make the video stutter.
    pub fn sync_to(&mut self, external: f64, tolerance: f64) {
        if self.playing && (self.now() - external).abs() > tolerance {
            self.set_time(external);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn paused_clock_does_not_advance() {
        let mut c = PlaybackClock::default();
        c.set_time(5.0);
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(c.now(), 5.0);
    }

    #[test]
    fn playing_clock_advances_with_speed() {
        let mut c = PlaybackClock::default();
        c.set_speed(2.0);
        c.set_time(1.0);
        c.play();
        std::thread::sleep(Duration::from_millis(100));
        let t = c.now();
        assert!(t > 1.15 && t < 1.6, "t={t}");
        c.pause();
        let p = c.now();
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(c.now(), p);
    }

    #[test]
    fn sync_only_on_large_drift() {
        let mut c = PlaybackClock::default();
        c.set_time(10.0);
        c.play();
        c.sync_to(10.01, 0.05);
        assert!((c.now() - 10.0).abs() < 0.02);
        c.sync_to(12.0, 0.05);
        assert!((c.now() - 12.0).abs() < 0.02);
    }
}
