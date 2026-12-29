//! Observable current piece + previews. No random stream or hidden draws.
use crate::Piece;

/// Bound all branches by the same lock count, even if empty Hold costs a preview.
pub fn horizon(visible: &[Piece], held: Option<Piece>, depth: usize) -> usize {
    let reserve = usize::from(held.is_none() && visible.len() > 1);
    depth.min(visible.len() - reserve)
}

#[derive(Clone, Copy)]
pub struct Draw {
    pub piece: Piece,
    pub stored: Option<Piece>,
    pub consumed: usize,
}

/// Some games charge time for Hold even when it exchanges equal pieces.
/// Leave duplicate elimination and timing to the caller.
pub fn draw(visible: &[Piece], held: Option<Piece>, hold: bool) -> Option<Draw> {
    let current = *visible.first()?;
    let (piece, stored, consumed) = if !hold {
        (current, held, 1)
    } else if let Some(piece) = held {
        (piece, Some(current), 1)
    } else {
        (*visible.get(1)?, Some(current), 2)
    };
    Some(Draw {
        piece,
        stored,
        consumed,
    })
}
