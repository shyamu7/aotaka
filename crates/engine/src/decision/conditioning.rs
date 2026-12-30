//! Root-conditioned linear evaluation. Nana MIT 3cb49c6, Paul Anderson.
//! Orders follow OpponentConditioning.hpp, Eval.cpp and Config.hpp. See
//! third_party/nana/LICENSE. Scores use local units; no opponent simulator.
use super::Settings;
use crate::{
    Board, Piece, Spin,
    features::{Surface, heights, well_depth},
    slots,
};
use serde::Serialize;
use serde_json::{Value, json};

// Preserve the original source literals and their pinned extraction.
#[allow(clippy::excessive_precision)]
mod weights;
use weights::{R, U, V};

/// Only public information, captured once before expansion. Missing Hold
/// or preview features are zero. A missing opponent disables all shifts.
pub struct Public<'a> {
    pub board: &'a Board,
    pub pending: u64,
    pub b2b: u32,
    pub combo: u32,
    pub held: Option<Piece>,
    pub queue: &'a [Piece],
}

pub struct Placement<'a> {
    pub board: &'a Board,
    pub held: Option<Piece>,
    pub remaining: &'a [Piece],
    pub piece: Piece,
    pub spin: Spin,
    pub pc: bool,
    pub b2b_before: bool,
    pub b2b_after: bool,
    pub lines: u8,
    pub raw: u64,
    pub sent: u64,
    pub effort: u32,
    pub terrain: i64,
}

struct Geometry {
    surface: Surface,
    bottom: i32,
    high_cavities: i32,
    spawn: i32,
    overhangs: i32,
    covered: i32,
    covered_sq: i32,
    transitions: i32,
    well: usize,
    depth: i32,
    quad: bool,
}

impl Geometry {
    fn measure(b: &Board) -> Self {
        // Nana models a 32-row bitboard. Keep the local judge's 40 rows
        // outside this projection; the public enemy is masked to 20 below.
        let b = Board(b.0.map(|col| col & u64::from(u32::MAX)));
        let h = heights(&b);
        let surface = Surface::measure(&b, &h, None);
        let well = (0..10).min_by_key(|&x| h[x]).unwrap();
        let bottom = h[well];
        let shaft = well_depth(&b, well, bottom as u32) as i32;
        let depth = shaft.min((20 - bottom).max(0));
        let quad = surface.peak == bottom + 4 && shaft == 4;
        let spawn = (*h[3..7].iter().max().unwrap() - 12).max(0);
        let mut transitions = 64 - b.0[0].count_ones() as i32 - b.0[9].count_ones() as i32;
        let (mut overhangs, mut covered, mut covered_sq, mut high_cavities) = (0, 0, 0, 0);
        for (i, &col) in b.0.iter().enumerate() {
            let mut holes = !col & ((1u64 << h[i]) - 1);
            let mut side = 0;
            if i > 0 {
                side |= !0u64 << h[i - 1];
                transitions += (col ^ b.0[i - 1]).count_ones() as i32;
            }
            if i < 9 {
                side |= !0u64 << h[i + 1];
            }
            high_cavities += (holes >> 10).count_ones() as i32;
            overhangs += (holes & side).count_ones() as i32;
            while holes != 0 {
                let cells = (col >> (holes.trailing_zeros() + 1)).count_ones() as i32;
                covered += cells;
                covered_sq += cells * cells;
                holes &= holes - 1;
            }
        }
        Self {
            surface,
            bottom,
            high_cavities,
            spawn,
            overhangs,
            covered,
            covered_sq,
            transitions,
            well,
            depth,
            quad,
        }
    }
}

impl Public<'_> {
    fn features(&self) -> [f64; 33] {
        let b = Board(self.board.0.map(|n| n & ((1 << 20) - 1)));
        let g = Geometry::measure(&b);
        let s = g.surface;
        let mut f = [0; 33];
        f[..9].copy_from_slice(&[
            g.bottom,
            s.peak,
            s.holes,
            g.overhangs,
            g.covered,
            g.covered_sq,
            s.roughness,
            s.squared_roughness,
            g.transitions,
        ]);
        f[9 + g.well] = 1;
        let q = &self.queue[..self.queue.len().min(6)];
        let distance = if self.held == Some(Piece::T) {
            0
        } else {
            q.iter().position(|&p| p == Piece::T).unwrap_or(q.len()) as i32
        };
        f[19..].copy_from_slice(&[
            g.depth,
            (s.peak > 10) as i32,
            (s.peak > 15) as i32,
            (s.peak <= 4) as i32,
            (s.peak == 0) as i32,
            g.quad as i32,
            g.high_cavities,
            g.spawn,
            self.pending.min(40) as i32,
            self.b2b.min(40) as i32,
            self.combo.min(40) as i32,
            (self.held == Some(Piece::I)) as i32,
            (self.held == Some(Piece::T)) as i32,
            distance,
        ]);
        f.map(f64::from)
    }
}

impl Placement<'_> {
    fn features(&self) -> [f64; 48] {
        let g = Geometry::measure(self.board);
        let s = g.surface;
        let mut f = [0; 48];
        let lines = usize::from(self.lines.min(4));
        f[lines] = 1;
        match self.spin {
            Spin::Full if lines < 4 => f[5 + lines] = 1,
            Spin::Mini if lines < 3 => f[9 + lines] = 1,
            _ => {}
        }
        let time = self.effort.min(40) as i32 + if lines > 0 { 40 } else { 0 };
        f[12..18].copy_from_slice(&[
            self.pc as i32,
            (self.piece == Piece::T && self.spin != Spin::Full) as i32,
            (self.b2b_before && lines > 0 && (lines == 4 || self.spin != Spin::None)) as i32,
            if lines > 0 {
                self.raw.min(100) as i32
            } else {
                0
            },
            time,
            0,
        ]);
        f[18..31].copy_from_slice(&[
            (s.peak > 10) as i32,
            (s.peak > 15) as i32,
            (s.peak <= 4) as i32,
            s.holes,
            s.holes * s.holes,
            g.overhangs,
            g.overhangs * g.overhangs,
            s.peak,
            g.quad as i32,
            g.covered,
            g.covered_sq,
            s.roughness,
            s.squared_roughness,
        ]);
        f[31 + g.well] = 1;
        f[41..44].copy_from_slice(&[g.depth.min(17), g.transitions, self.b2b_after as i32]);
        let slots = slots::project(self.board, self.held, self.remaining, 3);
        f[46] = slots.doubles as i32;
        if slots.fills > slots.doubles {
            f[44 + (slots.lines - 2 * slots.doubles) as usize] += 1;
        }
        let mut f = f.map(f64::from);
        f[17] = f64::from((s.peak - 10).max(0) * time) / 10.;
        f
    }
}
fn dot(x: &[f64], w: &[f64]) -> f64 {
    x.iter().zip(w).map(|(a, b)| a * b).sum()
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Condition {
    pub active: bool,
    pub strength: i32,
    signals: [i32; 2],
    weights: [i32; 4],
    reward: Reward,
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize)]
struct Reward {
    attack: i32,
    terrain: i32,
}

/// Four additive columns. A path carries the rewards of completed edges,
/// but replaces the estimated terrain at every new leaf.
#[derive(Default, Clone, Copy, Debug)]
pub struct Basis {
    gain: [i32; 4],
    terrain: [i32; 4],
}
impl Basis {
    pub fn extend(self, edge: Self, discount: i32) -> Self {
        Self {
            gain: std::array::from_fn(|i| {
                self.gain[i] + edge.gain[i] * discount.clamp(0, 100) / 100
            }),
            terrain: edge.terrain,
        }
    }
    fn total(self) -> [i32; 4] {
        std::array::from_fn(|i| self.gain[i] + self.terrain[i])
    }
}

impl Condition {
    pub fn new(s: &Settings, enemy: Option<Public<'_>>) -> Self {
        if s.conditioning == 0 {
            return Self::default();
        }
        let mut result = Self {
            strength: s.conditioning,
            weights: [
                s.condition_term1,
                s.condition_term2,
                s.condition_attack,
                s.condition_terrain,
            ],
            ..Self::default()
        };
        if let Some(view) = enemy {
            let x = view.features();
            result.active = true;
            result.signals =
                U.map(|row| (dot(&row, &x) * 10000.).round().clamp(-80000., 80000.) as i32);
            let shift = |k: usize| {
                (0..2)
                    .map(|i| R[i][k] * f64::from(result.signals[i]))
                    .sum::<f64>()
                    .round() as i32
            };
            result.reward = Reward {
                attack: shift(0),
                terrain: shift(1),
            };
        }
        result
    }
    /// The cache must distinguish any two effective evaluation directions.
    /// Do not key on invisible data, timestamps or the opponent's identity.
    pub fn append_key(self, key: &mut Vec<u8>) {
        key.push(u8::from(self.active));
        if self.active {
            key.extend(self.strength.to_le_bytes());
            for n in self.signals.into_iter().chain(self.weights) {
                key.extend(n.to_le_bytes())
            }
        }
    }

    pub fn edge(self, step: Placement<'_>) -> Basis {
        if !self.active {
            return Basis::default();
        }
        let x = step.features();
        let mut b = Basis::default();
        // Local terrain and attack are O(100) points per line of value.
        // Preserve 100 subunits per point so small directions survive fitting.
        let scaled = |v: f64| v.round().clamp(-1_000_000., 1_000_000.) as i32;
        for (i, v) in V.iter().enumerate() {
            let gate = f64::from(self.signals[i]) / 10000.;
            b.gain[i] = scaled(gate * dot(&x[..18], &v[..18]));
            b.terrain[i] = scaled(gate * dot(&x[18..], &v[18..]));
        }
        b.gain[2] = scaled(f64::from(self.reward.attack) * step.sent.min(100) as f64);
        b.terrain[3] = scaled(
            f64::from(self.reward.terrain) * step.terrain.clamp(-10000, 10000) as f64 / 100.,
        );
        b
    }
    fn weighted(self, values: [i32; 4]) -> i32 {
        let sum: i64 = values
            .into_iter()
            .zip(self.weights)
            .map(|(v, w)| i64::from(v) * i64::from(w))
            .sum();
        (sum * i64::from(self.strength) / 10000) as i32
    }
    pub fn score(self, b: Basis) -> i32 {
        self.weighted(b.total())
    }
    pub fn backup(self, b: Basis) -> (i64, i64) {
        (
            i64::from(self.weighted(b.gain)),
            i64::from(self.weighted(b.terrain)),
        )
    }
    pub fn report(self, rows: impl Iterator<Item = (usize, String, i64, Basis)>) -> Value {
        let mut value = json!(self);
        let data: Vec<_> = if self.active {
            rows.map(|(root, input, score, b)| {
                let delta = self.score(b);
                json!({"root":root,"input":input,"base":score-i64::from(delta),"score":score,
                       "delta":delta,"basis":b.total()})
            })
            .collect()
        } else {
            vec![]
        };
        value["rows"] = json!(data);
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn settings() -> Settings {
        Settings {
            conditioning: 10,
            ..Default::default()
        }
    }
    fn enemy(board: &Board) -> Public<'_> {
        Public {
            board,
            pending: 0,
            b2b: 0,
            combo: 0,
            held: None,
            queue: &[],
        }
    }
    #[test]
    fn conditional_gates_match_pinned_rows_and_mask_opponent() {
        let empty = Board::default();
        let s = settings();
        let a = Condition::new(&s, Some(enemy(&empty)));
        // 64 wall transitions, low, well 0 and perfect clear. Independently
        // dotted against the two named rows in upstream Config.hpp.
        assert_eq!(a.signals, [-6007, -4619]);
        // The well feature is capped to row 20, quad readiness is not.
        let mut high = Board([15 << 18; 10]);
        high.0[9] = 1 << 17;
        let shape = Geometry::measure(&high);
        assert!(shape.quad);
        assert_eq!(shape.depth, 2);
        let hidden = Board([1 << 20; 10]);
        assert_eq!(a, Condition::new(&s, Some(enemy(&hidden))));
        let mut view = enemy(&empty);
        view.queue = &[Piece::I, Piece::S, Piece::T];
        assert_eq!(view.features()[32], 2.);
        view.held = Some(Piece::T);
        assert_eq!(view.features()[32], 0.);
        let b = Condition::new(&s, Some(view));
        let key = |d: Condition| {
            let mut k = vec![];
            d.append_key(&mut k);
            k
        };
        assert_ne!(key(a), key(b));
        assert_eq!(key(Condition::new(&s, None)), key(Condition::default()));
        let mut s = s;
        s.condition_term2 += 1;
        assert_ne!(key(a), key(Condition::new(&s, Some(enemy(&empty)))));
    }
    #[test]
    fn conditional_term_and_reward_columns_follow_the_actual_path() {
        let board = Board::default();
        let c = Condition::new(&settings(), Some(enemy(&board)));
        let b = c.edge(Placement {
            board: &board,
            held: None,
            remaining: &[],
            piece: Piece::I,
            spin: Spin::None,
            pc: true,
            b2b_before: true,
            b2b_after: true,
            lines: 4,
            raw: 10,
            sent: 7,
            effort: 3,
            terrain: -700,
        });
        assert_eq!(b.gain[2], c.reward.attack * 7);
        assert_eq!(b.terrain[3], -7 * c.reward.terrain);
        assert_ne!(c.backup(b).0, 0);
        assert_ne!(c.backup(b).1, 0);
        let line = b.extend(b, 100);
        for i in 0..4 {
            assert_eq!(line.total()[i], 2 * b.gain[i] + b.terrain[i]);
        }
        let d = c.report(std::iter::once((2, "H".into(), 90, line)));
        assert_eq!(d["rows"][0]["base"], 90 - c.score(line));
    }
    #[test]
    fn conditional_defaults_do_not_change_legacy_snapshots() {
        let s = Settings::default();
        assert!(json!(s).get("condition_attack").is_none());
        assert_eq!(s.expanded()["condition_attack"], 10);
        let mut bad = settings();
        bad.condition_terrain = 101;
        assert!(bad.validate(crate::policy::Rules::Jstris).is_err());
    }
}
