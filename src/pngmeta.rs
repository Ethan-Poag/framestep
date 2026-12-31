//! PNG metadata helpers: FrameStep shot IDs, text-chunk reading, raw-pixel hashing.
//!
//! None of these functions change pixel data. `embed_png_text` splices extra `tEXt` chunks
//! into an existing PNG byte stream (right after `IHDR`), so the compressed image data is copied verbatim.

use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

pub const KEY_SHOT_ID: &str = "FrameStep-Shot-ID";
pub const KEY_ROLE: &str = "FrameStep-Role";
pub const KEY_SOURCE_SHOT_ID: &str = "FrameStep-Source-Shot-ID";
/// `1` when the frame-number stamp is part of the pixels (v0.3 clean PNG): nothing may draw the stamp again.
pub const KEY_STAMP_BURNED: &str = "FrameStep-Stamp-Burned";
pub const ROLE_VIRGIN: &str = "virgin";
pub const ROLE_EXPORT: &str = "export";
pub const ROLE_EXPORT_CLEAN: &str = "export-clean";

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// A fresh, unique 128-bit id formatted like a UUID (`8-4-4-4-12` lower-case hex). Unique even in tight loops
/// (process-wide counter) and across processes (time, pid, address entropy are hashed in).
pub fn new_uuid() -> String {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let local = 0u8;
    let mut h = Sha256::new();
    h.update(nanos.to_le_bytes());
    h.update(n.to_le_bytes());
    h.update(std::process::id().to_le_bytes());
    h.update((&local as *const u8 as usize).to_le_bytes());
    h.update(format!("{:?}", std::thread::current().id()));
    let d = h.finalize();
    let hex: String = d[..16].iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

/// All text chunks (`tEXt`, `zTXt`, `iTXt`) found before the image data, as (keyword, text). Pixels are not decoded.
pub fn read_png_text(path: &Path) -> Vec<(String, String)> {
    let Ok(f) = std::fs::File::open(path) else { return vec![] };
    let Ok(reader) = png::Decoder::new(std::io::BufReader::new(f)).read_info() else { return vec![] };
    let info = reader.info();
    let mut out: Vec<(String, String)> = info.uncompressed_latin1_text.iter().map(|c| (c.keyword.clone(), c.text.clone())).collect();
    out.extend(info.compressed_latin1_text.iter().filter_map(|c| c.get_text().ok().map(|t| (c.keyword.clone(), t))));
    out.extend(info.utf8_text.iter().filter_map(|c| c.get_text().ok().map(|t| (c.keyword.clone(), t))));
    out
}

pub fn text_value(texts: &[(String, String)], key: &str) -> Option<String> {
    texts.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

/// SHA-256 (lower-case hex) of the raw RGBA8 pixel bytes (row-major, no size header).
pub fn pixel_hash(img: &image::RgbaImage) -> String {
    hex(&Sha256::digest(img.as_raw()))
}

/// `pixel_hash` of a PNG file (decoded to RGBA8). `None` if it cannot be decoded.
pub fn pixel_hash_of_file(path: &Path) -> Option<String> {
    image::open(path).ok().map(|i| pixel_hash(&i.to_rgba8()))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

/// Insert `tEXt` chunks right after `IHDR` of an existing PNG without touching any other byte.
/// Existing chunks with the same keywords are removed first so the values stay unambiguous.
pub fn embed_png_text(png_bytes: &[u8], texts: &[(&str, &str)]) -> Result<Vec<u8>, String> {
    const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if png_bytes.len() < 8 || png_bytes[..8] != SIG {
        return Err("not a PNG".into());
    }
    let mut out = Vec::with_capacity(png_bytes.len() + 64 * texts.len());
    out.extend_from_slice(&SIG);
    let mut pos = 8;
    let mut inserted = false;
    while pos + 12 <= png_bytes.len() {
        let len = u32::from_be_bytes(png_bytes[pos..pos + 4].try_into().unwrap()) as usize;
        let end = pos + 12 + len;
        if end > png_bytes.len() {
            return Err("truncated PNG".into());
        }
        let ty = &png_bytes[pos + 4..pos + 8];
        let data = &png_bytes[pos + 8..pos + 8 + len];
        let replaced = ty == b"tEXt" && texts.iter().any(|(k, _)| data.split(|&b| b == 0).next() == Some(k.as_bytes()));
        if !replaced {
            out.extend_from_slice(&png_bytes[pos..end]);
        }
        if ty == b"IHDR" && !inserted {
            for (k, v) in texts {
                let mut body = Vec::with_capacity(k.len() + v.len() + 1);
                body.extend_from_slice(k.as_bytes());
                body.push(0);
                body.extend_from_slice(v.as_bytes());
                let mut chunk = b"tEXt".to_vec();
                chunk.extend_from_slice(&body);
                out.extend_from_slice(&(body.len() as u32).to_be_bytes());
                out.extend_from_slice(&chunk);
                out.extend_from_slice(&crc32(&chunk).to_be_bytes());
            }
            inserted = true;
        }
        pos = end;
    }
    if !inserted {
        return Err("PNG has no IHDR".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuids_are_unique_and_well_formed() {
        let set: std::collections::HashSet<String> = (0..5000).map(|_| new_uuid()).collect();
        assert_eq!(set.len(), 5000);
        let u = new_uuid();
        assert_eq!(u.len(), 36);
        assert!(u.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
    }

    #[test]
    fn crc_matches_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
