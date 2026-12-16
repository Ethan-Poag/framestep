//! Timeline flags: labelled markers at a frame. Pure logic; persistence in `project.rs`.

use crate::annotations::Rgba;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flag {
    pub id: u32,
    /// Frame number (presentation order, same numbering as the readout).
    pub frame: usize,
    /// Presentation time in seconds (informational; `frame` is authoritative).
    pub time: f64,
    pub label: String,
    pub color: Rgba,
}

/// Per-video data stored in `.framestep/videos/<file>.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct VideoData {
    pub version: u32,
    pub file: String,
    /// Sanity data: if the video changed since the flags were saved these differ.
    #[serde(default)]
    pub frame_count: usize,
    #[serde(default)]
    pub flags: Vec<Flag>,
}

pub const PALETTE: [Rgba; 6] = [
    [255, 170, 0, 255],
    [0, 200, 255, 255],
    [120, 230, 90, 255],
    [255, 90, 160, 255],
    [190, 130, 255, 255],
    [255, 235, 60, 255],
];

/// A flag list kept sorted by (frame, id).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Flags {
    pub items: Vec<Flag>,
}

impl Flags {
    pub fn from_vec(mut v: Vec<Flag>) -> Self {
        v.sort_by_key(|f| (f.frame, f.id));
        Self { items: v }
    }

    fn next_id(&self) -> u32 {
        self.items.iter().map(|f| f.id).max().unwrap_or(0) + 1
    }

    /// Add a flag at `frame`. An empty label becomes "Flag N". Returns its id.
    pub fn add(&mut self, frame: usize, time: f64, label: &str) -> u32 {
        let id = self.next_id();
        let label = if label.trim().is_empty() { format!("Flag {id}") } else { label.to_string() };
        let color = PALETTE[(id as usize - 1) % PALETTE.len()];
        self.items.push(Flag { id, frame, time, label, color });
        self.items.sort_by_key(|f| (f.frame, f.id));
        id
    }

    pub fn get(&self, id: u32) -> Option<&Flag> {
        self.items.iter().find(|f| f.id == id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Flag> {
        self.items.iter_mut().find(|f| f.id == id)
    }

    pub fn rename(&mut self, id: u32, label: &str) -> bool {
        self.get_mut(id).map(|f| f.label = label.to_string()).is_some()
    }

    pub fn remove(&mut self, id: u32) -> Option<Flag> {
        let i = self.items.iter().position(|f| f.id == id)?;
        Some(self.items.remove(i))
    }

    /// Move a flag to another frame (keeps the list sorted).
    pub fn move_to(&mut self, id: u32, frame: usize, time: f64) -> bool {
        let Some(f) = self.get_mut(id) else { return false };
        f.frame = frame;
        f.time = time;
        self.items.sort_by_key(|f| (f.frame, f.id));
        true
    }

    /// First flag strictly after `frame`.
    pub fn next_after(&self, frame: usize) -> Option<&Flag> {
        self.items.iter().find(|f| f.frame > frame)
    }

    /// Last flag strictly before `frame`.
    pub fn prev_before(&self, frame: usize) -> Option<&Flag> {
        self.items.iter().rev().find(|f| f.frame < frame)
    }

    /// Flags exactly on `frame`.
    pub fn at(&self, frame: usize) -> impl Iterator<Item = &Flag> {
        self.items.iter().filter(move |f| f.frame == frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_sorts_labels_and_unique_ids() {
        let mut f = Flags::default();
        let a = f.add(300, 10.0, "");
        let b = f.add(100, 3.3, "breach");
        let c = f.add(100, 3.3, "  ");
        assert_eq!((a, b, c), (1, 2, 3));
        assert_eq!(f.items.iter().map(|x| x.frame).collect::<Vec<_>>(), vec![100, 100, 300]);
        assert_eq!(f.get(a).unwrap().label, "Flag 1");
        assert_eq!(f.get(b).unwrap().label, "breach");
        assert_eq!(f.get(c).unwrap().label, "Flag 3");
        assert_ne!(f.get(a).unwrap().color, f.get(b).unwrap().color);
        // ids are never reused after deleting the highest
        f.remove(c);
        assert_eq!(f.add(5, 0.1, "x"), 3);
    }

    #[test]
    fn rename_move_delete() {
        let mut f = Flags::default();
        let a = f.add(10, 0.3, "a");
        let b = f.add(20, 0.6, "b");
        assert!(f.rename(a, "tail slap"));
        assert_eq!(f.get(a).unwrap().label, "tail slap");
        assert!(!f.rename(99, "nope"));
        assert!(f.move_to(a, 50, 1.6));
        assert_eq!(f.items.iter().map(|x| x.id).collect::<Vec<_>>(), vec![b, a]);
        assert!(f.remove(b).is_some());
        assert!(f.remove(b).is_none());
        assert_eq!(f.items.len(), 1);
    }

    #[test]
    fn next_and_previous_navigation() {
        let mut f = Flags::default();
        for fr in [10, 50, 50, 90] {
            f.add(fr, 0.0, "");
        }
        assert_eq!(f.next_after(0).unwrap().frame, 10);
        assert_eq!(f.next_after(10).unwrap().frame, 50);
        assert_eq!(f.next_after(50).unwrap().frame, 90);
        assert!(f.next_after(90).is_none());
        assert_eq!(f.prev_before(100).unwrap().frame, 90);
        assert_eq!(f.prev_before(90).unwrap().frame, 50);
        assert_eq!(f.prev_before(51).unwrap().frame, 50);
        assert!(f.prev_before(10).is_none());
        assert_eq!(f.at(50).count(), 2);
    }

    #[test]
    fn video_data_serde_round_trip() {
        let mut f = Flags::default();
        f.add(100, 3.3, "breach");
        let vd = VideoData { version: 1, file: "a.mp4".into(), frame_count: 180, flags: f.items.clone() };
        let json = serde_json::to_string_pretty(&vd).unwrap();
        let back: VideoData = serde_json::from_str(&json).unwrap();
        assert_eq!(vd, back);
        // tolerant of missing optional fields
        let v: VideoData = serde_json::from_str(r#"{"version":1,"file":"x.mp4"}"#).unwrap();
        assert!(v.flags.is_empty());
    }
}
