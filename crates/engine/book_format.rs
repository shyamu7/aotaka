//! A fixed record keeps the opening library out of the Rust syntax tree.
//! 10 columns in big-endian order, family index, piece letter (bit 7 means
//! PC-dependent), the remaining bag and extra piece, then four cell indices.
//! The two masks use the same piece order as aotaka_core::Piece.
pub const KEY: usize = 30;
pub const RECORD: usize = KEY + 8;
pub const ALL: u8 = 0x7f;

/// Cold Clear treats Hold as one more playable piece, with a duplicate kept
/// separately. A forced last draw is equivalent to holding it over a fresh bag.
pub fn hand(bag: u8, extra: u8) -> [u8; 2] {
    if bag.is_power_of_two() && extra == 0 {
        [ALL, bag]
    } else {
        [bag, extra]
    }
}

pub fn position(columns: &[u64; 10]) -> Option<[u8; KEY]> {
    let mut key = [0; KEY];
    for (col, chunk) in columns.iter().zip(key.chunks_exact_mut(3)) {
        if col >> 24 != 0 {
            return None;
        }
        chunk.copy_from_slice(&col.to_be_bytes()[5..]);
    }
    Some(key)
}
