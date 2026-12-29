//! Sparse occupancy and chain features. Fixed-point addition/subtraction
//! gives identical hidden sums after a clear, a rise or a full rebuild.
use super::*;
use std::sync::OnceLock;

struct Net {
    a: Vec<[i16; 16]>,
    b: [i32; 16],
    c: [i16; 16],
}
fn network() -> &'static Net {
    load(false)
}
fn load(long: bool) -> &'static Net {
    static LONG: OnceLock<Net> = OnceLock::new();
    static NET: OnceLock<Net> = OnceLock::new();
    (if long { &LONG } else { &NET }).get_or_init(|| {
        let mut m: serde_json::Value = serde_json::from_str(if long {
            include_str!("../../../../../profiles/lab/coach.json")
        } else {
            include_str!("../../../../../profiles/lab/nnue.json")
        })
        .unwrap();
        let net = Net {
            a: serde_json::from_value(m["a"].take()).unwrap(),
            b: serde_json::from_value(m["b"].take()).unwrap(),
            c: serde_json::from_value(m["c"].take()).unwrap(),
        };
        assert_eq!(net.a.len(), 415);
        net
    })
}
fn features(s: State) -> [u64; 11] {
    let mut bits = [0; 11];
    bits[..10].copy_from_slice(&s.board.0);
    bits[10] = s.chain.b2b as u64
        | (((s.held == Some(Piece::I)) as u64) << 1)
        | (((s.held == Some(Piece::T)) as u64) << 2)
        | (((1 << s.chain.streak.min(12)) - 1) << 3);
    bits
}
#[derive(Clone, Copy)]
pub(super) struct Acc {
    active: [u64; 11],
    z: [i32; 16],
}
pub(super) fn long_value(s: State) -> i32 {
    let net = load(true);
    let mut z = net.b;
    for (col, mut bits) in features(s).into_iter().enumerate() {
        while bits != 0 {
            for (v, w) in z
                .iter_mut()
                .zip(net.a[col * 40 + bits.trailing_zeros() as usize])
            {
                *v += i32::from(w);
            }
            bits &= bits - 1;
        }
    }
    (z.iter()
        .zip(net.c)
        .map(|(&v, w)| (v as f64 / 1024.).tanh() * f64::from(w))
        .sum::<f64>()
        * 40.
        / 1024.)
        .round() as i32
}
impl Acc {
    pub fn new(s: State) -> Self {
        Self {
            active: [0; 11],
            z: network().b,
        }
        .update(s)
    }
    pub fn update(mut self, s: State) -> Self {
        let net = network();
        for (col, now) in features(s).into_iter().enumerate() {
            let mut delta = now ^ self.active[col];
            self.active[col] = now;
            while delta != 0 {
                let bit = delta.trailing_zeros() as usize;
                let sign = if now & (1 << bit) != 0 { 1 } else { -1 };
                for (z, w) in self.z.iter_mut().zip(net.a[col * 40 + bit]) {
                    *z += sign * i32::from(w);
                }
                delta &= delta - 1;
            }
        }
        self
    }
    pub fn eval(&self) -> i32 {
        (self
            .z
            .iter()
            .zip(network().c)
            .map(|(&z, w)| (z as f64 / 1024.).tanh() * f64::from(w))
            .sum::<f64>()
            * (55. / 1024.))
            .round() as i32
    }
}
#[test]
fn sparse_matches_rebuild_and_numpy() {
    let mut s = State {
        board: Board([3, 5, 0, 1, 0, 0, 0, 0, 0, 0]),
        cursor: 0,
        pending: 0,
        held: Some(Piece::T),
        chain: Chain {
            streak: 3,
            b2b: true,
        },
    };
    let mut acc = Acc::new(s);
    assert_eq!(acc.eval(), -81);
    for i in 0..40 {
        s.board.0[i % 10] ^= 1 << i;
        s.chain.streak = i as u32;
        s.held = Some(Piece::I);
        acc = acc.update(s);
        assert_eq!(acc.z, Acc::new(s).z);
    }
    s.board = Board::default();
    assert_eq!(acc.update(s).z, Acc::new(s).z);
}
