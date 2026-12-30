//! A bounded list of local, replayable witnesses. Only protocol rank survives
//! from the remote candidate. Geometry, Hold and timing are checked by the game.
use serde_json::{Value, json};

pub const MAX_CANDIDATES: usize = 64;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Validation {
    #[default]
    First,
    All,
    Strict,
}

#[derive(Debug)]
pub struct Candidate<T> {
    pub rank: usize,
    pub input: T,
    pub equivalent: bool,
}

#[derive(Debug)]
pub struct Batch<T> {
    pub accepted: Vec<Candidate<T>>,
    pub rejected: Vec<(usize, &'static str)>,
    mode: Validation,
}

impl<T> Batch<T> {
    /// In strict mode no prefix is committed, even when the invalid item
    /// follows a legal move. An empty list is still an explicit forfeit.
    pub fn selected(&self) -> Result<Option<&Candidate<T>>, String> {
        if self.mode == Validation::Strict
            && let Some((rank, reason)) = self.rejected.first()
        {
            return Err(format!("TBP strict candidate #{rank} failed: {reason}"));
        }
        Ok(self.accepted.first())
    }

    pub fn audit(&self) -> Value {
        let mode = match self.mode {
            Validation::First => "first",
            Validation::All => "all",
            Validation::Strict => "strict",
        };
        json!({"mode":mode,
            "accepted":self.accepted.iter().map(|v|v.rank).collect::<Vec<_>>(),
            "rejected":self.rejected.iter().map(|&(rank,reason)|json!({"rank":rank,"reason":reason})).collect::<Vec<_>>()})
    }
}

/// Keep every distinct verified path for an optional local comparator. The
/// default selection respects bot order. Invalid and duplicate ranks never
/// receive the score, mate claim or diagnostics of another rank.
pub fn verify_candidates<T: PartialEq>(
    moves: &[Value],
    mode: Validation,
    mut check: impl FnMut(&Value) -> Result<(T, bool), &'static str>,
) -> Result<Batch<T>, String> {
    if moves.len() > MAX_CANDIDATES {
        return Err(format!("TBP candidate limit exceeded ({MAX_CANDIDATES})"));
    }
    let mut batch = Batch {
        accepted: vec![],
        rejected: vec![],
        mode,
    };
    for (rank, mv) in moves.iter().enumerate() {
        match check(mv) {
            Err(reason) => batch.rejected.push((rank, reason)),
            Ok((_, true)) if mode == Validation::Strict => {
                batch.rejected.push((rank, "spin mismatch"))
            }
            Ok((input, _)) if batch.accepted.iter().any(|c| c.input == input) => {
                batch.rejected.push((rank, "duplicate input"))
            }
            Ok((input, equivalent)) => {
                batch.accepted.push(Candidate {
                    rank,
                    input,
                    equivalent,
                });
                if mode == Validation::First {
                    break;
                }
            }
        }
    }
    Ok(batch)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verify_every_item_before_commit() {
        let moves = [json!(5), json!(2), json!(2), Value::Null, json!(3)];
        let check = |m: &Value| m.as_u64().map(|n| (n, n == 3)).ok_or("invalid target");
        let first = verify_candidates(&moves, Validation::First, check).unwrap();
        assert_eq!(first.accepted.len(), 1);
        assert!(first.rejected.is_empty());
        let all = verify_candidates(&moves, Validation::All, check).unwrap();
        assert_eq!(all.audit()["accepted"], json!([0, 1, 4]));
        assert_eq!(
            all.rejected,
            [(2, "duplicate input"), (3, "invalid target")]
        );
        assert_eq!(all.selected().unwrap().unwrap().input, 5);
        let strict = verify_candidates(&moves, Validation::Strict, check).unwrap();
        assert_eq!(strict.audit()["accepted"], json!([0, 1]));
        assert_eq!(strict.rejected.last(), Some(&(4, "spin mismatch")));
        assert!(strict.selected().is_err());
        let legal = verify_candidates(&moves[..2], Validation::Strict, check).unwrap();
        assert_eq!(legal.selected().unwrap().unwrap().rank, 0);
        assert!(verify_candidates(&vec![Value::Null; 65], Validation::All, check).is_err());
    }
}
