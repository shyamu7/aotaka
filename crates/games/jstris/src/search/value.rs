use super::*;
use std::sync::OnceLock;

struct Model {
    a: [[f64; 12]; 16],
    b: [f64; 12],
    c: [f64; 12],
}
static MODEL: OnceLock<Model> = OnceLock::new();
pub(super) fn value(s: &State) -> i32 {
    let net = MODEL.get_or_init(|| {
        let mut j: serde_json::Value =
            serde_json::from_str(include_str!("../../../../../profiles/lab/value.json")).unwrap();
        Model {
            a: serde_json::from_value(j["a"].take()).unwrap(),
            b: serde_json::from_value(j["b"].take()).unwrap(),
            c: serde_json::from_value(j["c"].take()).unwrap(),
        }
    });
    let h = heights(&s.board);
    let mut x = [0; 16];
    x[..10].copy_from_slice(&h);
    x[10] = h.iter().sum::<i32>() - s.board.0.iter().map(|v| v.count_ones() as i32).sum::<i32>();
    x[11] = h.windows(2).map(|p| (p[0] - p[1]).abs()).sum();
    x[12] = s.chain.b2b as i32;
    x[13] = s.chain.streak.min(12) as i32;
    x[14] = (s.held == Some(Piece::T)) as i32;
    x[15] = (s.held == Some(Piece::I)) as i32;
    let mut z = net.b;
    for (i, row) in net.a.iter().enumerate() {
        for (v, a) in z.iter_mut().zip(row) {
            *v += x[i] as f64 * a;
        }
    }
    // The training mean is constant across all candidates.
    (55.0 * z.iter().zip(net.c).map(|(v, c)| v.tanh() * c).sum::<f64>()).round() as i32
}

#[test]
fn matches_numpy_folded_model() {
    let s = State {
        board: Board([3, 5, 0, 1, 0, 0, 0, 0, 0, 0]),
        held: Some(Piece::T),
        cursor: 0,
        chain: Chain {
            b2b: true,
            streak: 3,
        },
        pending: 0,
    };
    assert_eq!(value(&s), -133);
}
