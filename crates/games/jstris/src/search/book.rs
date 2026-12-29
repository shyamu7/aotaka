//! Six-lock TSD templates. Match exact board and visible pieces only.
use super::*;
use live::View;
use std::sync::OnceLock;

struct Route {
    boards: [Board; 6],
    pieces: [Piece; 6],
    paths: [&'static str; 6],
}

fn routes() -> &'static [Route] {
    static BOOK: OnceLock<Vec<Route>> = OnceLock::new();
    BOOK.get_or_init(|| {
        include_str!("../../../../../profiles/lab/openers.txt")
            .lines()
            .map(|line| {
                use Piece::*;
                let mut route = Route {
                    boards: [Board::default(); 6],
                    pieces: [I; 6],
                    paths: [""; 6],
                };
                let mut board = Board::default();
                for (i, step) in line.split_whitespace().enumerate() {
                    let p = match step.as_bytes()[0] {
                        b'I' => I,
                        b'O' => O,
                        b'T' => T,
                        b'J' => J,
                        b'L' => L,
                        b'S' => S,
                        b'Z' => Z,
                        _ => unreachable!(),
                    };
                    route.boards[i] = board;
                    route.pieces[i] = p;
                    route.paths[i] = &step[1..];
                    let mv = moves::replay(&board, p, &step[1..]).expect("book path");
                    let lines = board.lock(&mv);
                    if i == 5 {
                        assert_eq!((p, mv.spin, lines), (T, Spin::Full, 2));
                    } else {
                        assert_eq!(lines, 0);
                    }
                }
                assert!(!route.paths[5].is_empty());
                route
            })
            .collect()
    })
}

pub(super) fn lookup(me: &View) -> Option<String> {
    let area = me.board.0.iter().map(|c| c.count_ones()).sum::<u32>();
    if area > 20 || !area.is_multiple_of(4) || me.due() != 0 {
        return None;
    }
    let i = (area / 4) as usize;
    'routes: for r in routes() {
        if r.boards[i] != me.board {
            continue;
        }
        let mut hold = me.held;
        let mut q = me.queue.iter().copied();
        let mut first = 'P';
        for (j, &piece) in r.pieces[i..].iter().enumerate() {
            let current = q.next();
            if current != Some(piece) {
                // A last hold may use the reserve even if the next current
                // piece has not been revealed yet. Never inspect that piece.
                let swapped = hold.or_else(|| q.next());
                if swapped != Some(piece) {
                    continue 'routes;
                }
                hold = current;
                if j == 0 {
                    first = 'S';
                }
            }
        }
        return Some(format!("{first}{}", r.paths[i]));
    }
    None
}

#[test]
fn book_coverage() {
    use Piece::*;
    fn walk(bag: &mut [Piece; 7], i: usize) -> usize {
        if i < 7 {
            let mut hits = 0;
            for j in i..7 {
                bag.swap(i, j);
                hits += walk(bag, i + 1);
                bag.swap(i, j);
            }
            return hits;
        }
        let mut me = View {
            rotations: Default::default(),
            board: Board::default(),
            held: None,
            chain: Chain::default(),
            bag: Default::default(),
            packets: vec![],
            cadence: 500u32.into(),
            delayed: vec![],
            queue: [I; 6],
        };
        for step in 0..6 {
            let cursor = step + usize::from(me.held.is_some());
            me.queue = std::array::from_fn(|j| bag[(cursor + j) % 7]);
            let Some(action) = lookup(&me) else {
                assert_eq!(step, 0);
                return 0;
            };
            assert!(
                lookup(&View {
                    packets: vec![1],
                    ..me.clone()
                })
                .is_none()
            );
            let mut p = me.queue[0];
            if action.starts_with('S') {
                p = me.held.replace(p).unwrap_or(me.queue[1]);
            }
            let mv = moves::replay(&me.board, p, &action[1..]).unwrap();
            let lines = me.board.judge(&mv).unwrap();
            if step == 5 {
                assert_eq!((p, mv.spin, lines), (T, Spin::Full, 2))
            } else {
                assert_eq!(lines, 0)
            }
        }
        1
    }
    let hits = walk(&mut [I, O, T, S, Z, J, L], 0);
    eprintln!("TSD coverage {hits}/5040");
    assert_eq!(hits, 1406);
}
