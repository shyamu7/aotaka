//! A configured seat has a fixed route, a projected observation and a proposal.
//! Only a referee (or a host's legal play) can confirm the proposal.
use crate::policy::{Policy, Rules, Search, Visibility};
use crate::{Board, Piece};
use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    JstrisBeam,
    TetrioPlanner,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Binding<'a> {
    pub rules: Rules,
    pub backend: Backend,
    pub base: &'a str,
    pub search: Search,
    #[serde(skip_serializing_if = "crate::exploration::Settings::is_default")]
    pub exploration: &'a crate::exploration::Settings,
    #[serde(skip_serializing_if = "crate::scoring::Scoring::is_default")]
    pub scoring: &'a crate::scoring::Scoring,
    #[serde(skip_serializing_if = "crate::strategy::Strategy::is_default")]
    pub strategy: &'a crate::strategy::Strategy,
    #[serde(skip_serializing_if = "crate::decision::Settings::is_default")]
    pub decision: &'a crate::decision::Settings,
    pub meter: bool,
    pub opponent: bool,
}

impl Policy {
    /// Project permissions once. A host may supply less, never more.
    pub fn binding(&self) -> Binding<'_> {
        Binding {
            rules: self.rules,
            backend: match self.rules {
                Rules::Jstris => Backend::JstrisBeam,
                Rules::TetrioS1 | Rules::TetrioS2 => Backend::TetrioPlanner,
            },
            base: &self.base,
            search: self.search,
            exploration: &self.exploration,
            scoring: &self.scoring,
            strategy: &self.strategy,
            decision: &self.decision,
            meter: self.visibility != Visibility::Own,
            opponent: self.visibility == Visibility::Both && self.opponent.enabled,
        }
    }
}

impl Search {
    /// The game clock never enters this calculation. Fixed-work Worker calls
    /// cannot read Instant, even to create an unused start timestamp.
    pub fn deadline(self, start: Instant) -> Result<Option<Instant>, String> {
        if self.budget_us == 0 {
            return Ok(None);
        }
        start
            .checked_add(Duration::from_micros(self.budget_us))
            .map(Some)
            .ok_or_else(|| "决策时限过大".into())
    }
}

/// Exact structural identity for comparing visible placements only.
/// It is deliberately NOT a transposition key or permission to reuse a plan.
/// Queue order, empty Hold and an unavailable draw remain distinguishable.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PositionKey {
    pub rules: Rules,
    pub columns: [u64; 10],
    pub visible: String,
    pub held: Option<String>,
}

impl PositionKey {
    pub fn new(rules: Rules, board: &Board, visible: &[Piece], held: Option<Piece>) -> Self {
        Self {
            rules,
            columns: board.0,
            visible: visible.iter().map(|p| format!("{p:?}")).collect(),
            held: held.map(|p| format!("{p:?}")),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Request<'a> {
    pub binding: Binding<'a>,
    pub ply: u64,
    pub position: PositionKey,
    /// Unknown and known zero have different meanings.
    pub incoming: Option<u64>,
    pub opponent_seen: bool,
}

impl<'a> Binding<'a> {
    pub fn request(
        self,
        ply: u64,
        board: &Board,
        visible: &[Piece],
        held: Option<Piece>,
        incoming: Option<u64>,
        opponent_seen: bool,
    ) -> Request<'a> {
        Request {
            binding: self,
            ply,
            position: PositionKey::new(self.rules, board, visible, held),
            incoming: incoming.filter(|_| self.meter),
            opponent_seen: self.opponent && opponent_seen,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Search,
    ReducedSearch,
    LegalReserve,
    HardDrop,
    NoPlan,
}

#[derive(Debug, Serialize)]
pub struct Proposal<'a> {
    #[serde(flatten)]
    pub request: Request<'a>,
    pub command: Option<String>,
    pub source: Source,
    pub expired: bool,
    pub depth: usize,
}

/// Join by seat and ply in the adapter. An outstanding command at a frame
/// cutoff is not a failed move. Only an actual lock may carry an event index.
#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Confirmation {
    NoPlan,
    Pending,
    Locked { matched: bool, event: usize },
}

impl Confirmation {
    pub fn resolve(proposed: Option<&str>, lock: Option<(&str, usize)>) -> Self {
        match lock {
            Some((actual, event)) => Self::Locked {
                matched: proposed == Some(actual),
                event,
            },
            None if proposed.is_some() => Self::Pending,
            None => Self::NoPlan,
        }
    }
}

/// Width schedule for one request. The last step always reaches the
/// configured width, including when it isn't a power of two.
pub fn widths(search: Search) -> impl Iterator<Item = usize> {
    let first = if search.initial_width == 0 {
        search.width
    } else {
        search.initial_width.min(search.width)
    };
    std::iter::successors(Some(first), move |&w| {
        (w < search.width).then(|| w.saturating_mul(2).min(search.width))
    })
}

/// Reserve a whole batch before dispatch. One slot is one parent, including
/// both draw choices. A timed-out batch still consumes its reservation.
pub struct WorkBudget {
    limit: u64,
    used: u64,
    refused: bool,
}

impl WorkBudget {
    pub fn new(limit: u64) -> Self {
        Self {
            limit,
            used: 0,
            refused: false,
        }
    }

    pub fn admit(&mut self, count: usize) -> bool {
        if self.refused {
            return false;
        }
        match self.used.checked_add(count as u64) {
            Some(n) if self.limit == 0 || n <= self.limit => {
                self.used = n;
                true
            }
            _ => {
                self.refused = true;
                false
            }
        }
    }

    pub fn used(&self) -> u64 {
        self.used
    }
    pub fn exhausted(&self) -> bool {
        self.refused
    }

    pub fn report(&self) -> serde_json::Value {
        serde_json::json!({"max_expansions":self.limit,"expansions":self.used,"exhausted":self.refused})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::Rules::*;
    use Piece::*;

    #[test]
    fn confirmation_only_uses_the_actual_lock() {
        use Confirmation::*;
        assert_eq!(Confirmation::resolve(None, None), NoPlan);
        assert_eq!(Confirmation::resolve(Some("PH"), None), Pending);
        assert_eq!(
            Confirmation::resolve(Some("PH"), Some(("SH", 3))),
            Locked {
                matched: false,
                event: 3
            }
        );
    }

    #[test]
    fn widening_reaches_the_cap_once_and_reserves_whole_layers() {
        let mut search = Policy::new(Jstris).search;
        search.width = 11;
        assert_eq!(widths(search).collect::<Vec<_>>(), [11]);
        search.initial_width = 3;
        assert_eq!(widths(search).collect::<Vec<_>>(), [3, 6, 11]);
        search.initial_width = 11;
        assert_eq!(widths(search).collect::<Vec<_>>(), [11]);

        let mut budget = WorkBudget::new(5);
        assert!(budget.admit(1) && budget.admit(3));
        assert!(!budget.admit(2));
        assert_eq!(budget.used(), 4);
        assert!(budget.exhausted());
        assert!(!budget.admit(1));
        let mut exact = WorkBudget::new(4);
        assert!(exact.admit(4));
        assert!(!exact.exhausted());
        assert!(WorkBudget::new(0).admit(usize::MAX));
    }

    #[test]
    fn structural_identity_keeps_draw_order_hold_and_season() {
        let key =
            |rule, queue: &[Piece], hold| PositionKey::new(rule, &Board::default(), queue, hold);
        let a = key(TetrioS1, &[T, I], None);
        assert_ne!(a, key(TetrioS2, &[T, I], None));
        assert_ne!(a, key(TetrioS1, &[I, T], None));
        assert_ne!(a, key(TetrioS1, &[T, I], Some(I)));
        assert_ne!(a, key(TetrioS1, &[T], None));
    }

    #[test]
    fn permissions_cannot_turn_missing_observations_into_zeros() {
        let mut p = Policy::new(Jstris);
        p.opponent.enabled = true;
        for v in [Visibility::Own, Visibility::Meter, Visibility::Both] {
            p.visibility = v;
            let req = |n| {
                p.binding()
                    .request(1, &Board::default(), &[T], None, n, true)
            };
            assert_eq!(req(None).incoming, None);
            assert_eq!(req(Some(0)).incoming, (v != Visibility::Own).then_some(0));
            assert_eq!(req(None).opponent_seen, v == Visibility::Both);
        }
    }
}
