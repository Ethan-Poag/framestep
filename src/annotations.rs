//! Annotation vector model. Coordinates are in screenshot (image) pixels. Everything here is
//! serde-serialisable so annotations stay editable after saving.

use serde::{Deserialize, Serialize};

pub type Pt = [f32; 2];
pub type Rgba = [u8; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    #[default]
    Normal,
    /// The "<file>  5m32s  frame25" label. Editable/movable/hideable like any text object.
    Stamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Kind {
    Text { pos: Pt, text: String, size: f32, bg: Option<Rgba> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    pub id: u32,
    #[serde(default)]
    pub role: Role,
    #[serde(default = "yes")]
    pub visible: bool,
    pub color: Rgba,
    pub width: f32,
    #[serde(flatten)]
    pub kind: Kind,
}

fn yes() -> bool {
    true
}

impl Annotation {
    pub fn new_stamp(id: u32, text: String, pos: Pt, size: f32, color: Rgba, bg: Option<Rgba>) -> Self {
        Self { id, role: Role::Stamp, visible: true, color, width: 1.0, kind: Kind::Text { pos, text, size, bg } }
    }
}

pub fn next_id(anns: &[Annotation]) -> u32 {
    anns.iter().map(|a| a.id).max().unwrap_or(0) + 1
}
