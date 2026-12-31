#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord,
)]
pub enum Piece {
    I,
    O,
    T,
    S,
    Z,
    J,
    L,
}
#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord,
)]
pub enum Spin {
    None,
    Mini,
    Full,
}

/// Ten columns. Bit zero is the floor, Ti retains 21 rows.
#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash,
)]
pub struct Board(pub [u64; 10]);
