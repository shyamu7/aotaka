//! The offline and timed paths share a single ordered kick profile.
use super::Offset;
use tetrisbot_core::srs::{RotationSystem, SRS_PLUS};

const ROTATION: &RotationSystem = &SRS_PLUS;

#[inline]
pub(super) fn offsets(i: bool, from: u8, to: u8) -> &'static [Offset] {
    let table = if i { &ROTATION.i } else { &ROTATION.jlstz };
    table.offsets(from as usize, ((to + 4 - from) % 4) as usize)
}
