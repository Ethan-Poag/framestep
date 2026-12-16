//! Packet-level index of a video stream: gives exact frame count, PTS-ordered frame numbers,
//! and the keyframe to restart decoding from for any frame.

use super::timebase::{FrameTable, TimeBase};

/// One demuxed video packet, in decode order.
#[derive(Clone, Copy, Debug)]
pub struct PacketInfo {
    /// pts if the packet has one, else dts.
    pub pts: i64,
    /// False when the container gave no pts for this packet (AVI, raw streams, ...).
    pub has_pts: bool,
    pub dts: Option<i64>,
    pub key: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct KeyEntry {
    pub pts: i64,
    /// Timestamp to hand to the demuxer when seeking to this keyframe (dts if known).
    pub seek_ts: i64,
    /// Frame number (presentation order) of this keyframe.
    pub frame: usize,
}

#[derive(Debug)]
pub struct VideoIndex {
    pub table: FrameTable,
    /// True if every packet carried a real pts. If false (e.g. some AVI files) decoded frames
    /// cannot be identified by pts and the decoder counts output frames from a known keyframe.
    pub pts_reliable: bool,
    /// Keyframes sorted by pts.
    pub keys: Vec<KeyEntry>,
}

impl VideoIndex {
    /// Build from packets in decode order. Packets without any timestamp are ignored.
    pub fn build(tb: TimeBase, packets: &[PacketInfo]) -> Self {
        let table = FrameTable::from_unsorted(tb, packets.iter().map(|p| p.pts).collect());
        let mut keys: Vec<KeyEntry> = packets
            .iter()
            .filter(|p| p.key)
            .filter_map(|p| {
                table.index_of_pts(p.pts).map(|frame| KeyEntry {
                    pts: p.pts,
                    seek_ts: p.dts.unwrap_or(p.pts),
                    frame,
                })
            })
            .collect();
        keys.sort_by_key(|k| k.pts);
        keys.dedup_by_key(|k| k.pts);
        if keys.first().map(|k| k.frame) != Some(0) && !table.is_empty() {
            // Stream does not start on a flagged keyframe (broken/TS cut): decode from the start.
            keys.insert(0, KeyEntry { pts: table.pts[0], seek_ts: i64::MIN, frame: 0 });
        }
        let pts_reliable = packets.iter().all(|p| p.has_pts);
        Self { table, pts_reliable, keys }
    }

    pub fn frame_count(&self) -> usize {
        self.table.len()
    }

    /// Index into `keys` of the keyframe to start decoding from in order to produce frame `n`:
    /// the last keyframe whose pts is <= pts of `n`. (Leading B-frames of an open GOP have a pts
    /// *before* their keyframe and therefore resolve to the previous keyframe, which is right.)
    pub fn key_index_for(&self, n: usize) -> usize {
        let p = self.table.pts[n];
        self.keys.partition_point(|k| k.pts <= p).saturating_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pk(pts: i64, dts: i64, key: bool) -> PacketInfo {
        PacketInfo { pts, has_pts: true, dts: Some(dts), key }
    }

    /// Classic IBBP, decode order: I0 P3 B1 B2 P6 B4 B5 ...  (pts in frame units)
    fn ibbp(n: i64) -> Vec<PacketInfo> {
        let mut v = vec![];
        let mut g = 0;
        while g < n {
            // GOP of 6 frames: I B B P B B  with display idx g..g+5; decode: I P B B (P2) B B
            v.push(pk(g, g - 2, true));
            v.push(pk(g + 3, g - 1, false));
            v.push(pk(g + 1, g, false));
            v.push(pk(g + 2, g + 1, false));
            v.push(pk(g + 5, g + 2, false));
            v.push(pk(g + 4, g + 3, false));
            g += 6;
        }
        v
    }

    #[test]
    fn display_order_numbering_and_key_lookup() {
        let idx = VideoIndex::build(TimeBase::new(1, 30), &ibbp(24));
        assert_eq!(idx.frame_count(), 24);
        assert_eq!(idx.keys.len(), 4);
        assert_eq!(idx.keys.iter().map(|k| k.frame).collect::<Vec<_>>(), vec![0, 6, 12, 18]);
        // frames inside GOP 1 start from key 1
        for n in 6..12 {
            assert_eq!(idx.key_index_for(n), 1, "frame {n}");
        }
        assert_eq!(idx.key_index_for(0), 0);
        assert_eq!(idx.key_index_for(5), 0);
        assert_eq!(idx.key_index_for(23), 3);
    }

    #[test]
    fn seek_ts_uses_dts() {
        let idx = VideoIndex::build(TimeBase::new(1, 30), &ibbp(12));
        assert_eq!(idx.keys[1].seek_ts, 4); // pts 6, dts 6-2
    }

    #[test]
    fn missing_leading_key_gets_synthetic_start() {
        let pk2 = vec![pk(0, 0, false), pk(1, 1, false), pk(2, 2, true), pk(3, 3, false)];
        let idx = VideoIndex::build(TimeBase::new(1, 30), &pk2);
        assert_eq!(idx.keys[0].frame, 0);
        assert_eq!(idx.keys[0].seek_ts, i64::MIN);
        assert_eq!(idx.key_index_for(1), 0);
        assert_eq!(idx.key_index_for(3), 1);
    }
}
