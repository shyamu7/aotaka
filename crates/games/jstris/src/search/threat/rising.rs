//! Offline diagnostics for a *single* known packet. The witness is
//! conditional on one hole column and must never authorize a live response.
use super::*;

pub(crate) struct Conditional {
    pub lock: usize,
    pub rise: u8,
    pub holes: Vec<usize>,
    pub same_prefix_holes: Vec<usize>,
    pub nodes: usize,
}

/// If g rows rise, their 9g occupied cells must also be cleared. The
/// insertion itself consumes a non-clear, so at most 4(k-1) rows can go.
/// Before insertion, any old cell above row r-g cannot be cleared in time.
pub(crate) fn rising_pc(v: &View) -> Option<Conditional> {
    let (packet, due) = match (&v.packets[..], &v.delayed[..]) {
        ([n], []) => (*n, 0),
        ([], [(n, t)]) if *t <= v.cadence.elapsed(1) => (*n, 1),
        _ => return None,
    };
    let board = Board(v.board.0.map(|c| c & VISIBLE));
    let area: u32 = board.0.iter().map(|c| c.count_ones()).sum();
    let height = board.0.iter().map(|c| 64 - c.leading_zeros()).max()?;
    for k in 2..=3 {
        // g = A+4k (mod 10), with 1 <= g <= 8, so there is at most
        // one count per k. A two-lock witness must insert the full packet.
        let cells = area + 4 * k;
        let g = cells % 10;
        let rows = (cells + 9 * g) / 10;
        if g == 0
            || g > u32::from(packet)
            || height + g > rows
            || rows > 4 * (k - 1)
            || k == 2 && (due != 0 || g != u32::from(packet))
        {
            continue;
        }
        // A two-lock target uses g = packet <= 4. A three-lock target
        // would need four more rows from that same packet, so is exclusive.
        let mut test = Prefix {
            queue: &v.queue,
            rotations: v.rotations,
            due,
            lock: k as usize,
            g: g as u8,
            found: 0,
            best: 0,
            work: Alert::default(),
        };
        test.visit(
            State {
                board,
                held: v.held,
                cursor: 0,
                chain: v.chain,
                pending: u32::from(packet),
            },
            rows - g,
            0,
        );
        let holes = |mask: u16| (0..10).filter(|&x| mask & (1 << x) != 0).collect();
        return Some(Conditional {
            lock: k as usize,
            rise: g as u8,
            holes: holes(test.found),
            same_prefix_holes: holes(test.best),
            nodes: test.work.nodes,
        });
    }
    None
}

struct Prefix<'a> {
    queue: &'a [Piece; 6],
    rotations: moves::Rotations,
    due: usize,
    lock: usize,
    g: u8,
    found: u16,
    best: u16,
    work: Alert,
}

impl Prefix<'_> {
    fn visit(&mut self, state: State, top: u32, ply: usize) {
        if top == 0 || ply + 1 >= self.lock || state.pending < u32::from(self.g) {
            return;
        }
        let rotations = self.rotations;
        for (_, after, piece, _) in choices(state, self.queue) {
            rotations.for_each_lock_below(&state.board, piece, top, |cells, spin| {
                if self.best.count_ones() == 10 {
                    return;
                }
                self.work.nodes += 1;
                let mut next = after;
                let lines = next.board.lock_cells(&cells);
                let attack = next
                    .chain
                    .score(lines, spin, next.board == Board::default());
                next.pending = next.pending.saturating_sub(u32::from(attack.total()));
                if lines != 0 || ply < self.due {
                    self.visit(next, top - u32::from(lines), ply + 1);
                    return;
                }
                if next.pending != u32::from(self.g) {
                    return;
                }
                next.pending = 0;
                // The prefix is chosen before the column is revealed. A union
                // over different prefixes is not a single robust continuation.
                let mut mask = 0u16;
                for x in 0..10 {
                    let mut raised = next;
                    if raised.board.rise(self.g, x) {
                        continue;
                    }
                    // Reuse the no-rise legal solver only after the packet
                    // is on the board. Hole colors never come from the judge.
                    let mut probe = Probe {
                        queue: self.queue,
                        rotations,
                        delayed: [0; 3],
                        deadline: None,
                        alert: &mut self.work,
                    };
                    if probe
                        .find(raised, top + u32::from(self.g), ply + 1, self.lock)
                        .is_some()
                    {
                        mask |= 1 << x;
                    }
                }
                self.found |= mask;
                if mask.count_ones() > self.best.count_ones() {
                    self.best = mask;
                }
            });
        }
    }
}

#[test]
fn a_four_row_insert_opens_a_conditional_pc_without_revealing_its_hole() {
    use Piece::*;
    // 359502-1 P2 after lock 18. The hidden garbage stream is unavailable.
    let mut v = View {
        rotations: Default::default(),
        board: Board([0, 1, 1, 3, 3, 3, 3, 1, 0, 1]),
        queue: [I, L, Z, I, L, J],
        held: Some(T),
        chain: Chain {
            streak: 2,
            b2b: false,
        },
        bag: Default::default(),
        cadence: 200u32.into(),
        packets: vec![4],
        delayed: vec![],
    };
    let a = scan(&v, true, None);
    assert_eq!((a.target, a.sends), (Some(2), None));
    let conditional = rising_pc(&v).unwrap();
    assert_eq!((conditional.lock, conditional.rise), (3, 4));
    // Cross-check the ceiling-bounded search with the ordinary movement
    // generator, the replay path and the independent row-by-row referee.
    let mut top = v.board;
    let t = moves::replay(&top, T, "RRRRCCH").unwrap();
    assert_eq!(top.judge(&t).unwrap(), 0);
    for x in 0..10 {
        let mut b = top;
        assert!(!b.rise(4, x));
        let clears = |first, second| {
            moves::generate(&b, first).iter().any(|m| {
                let mut u = b;
                if u.judge(m).unwrap() == 0 {
                    return false;
                }
                moves::generate(&u, second).iter().any(|z| {
                    let mut r = u;
                    r.judge(z).unwrap() != 0 && r == Board::default()
                })
            })
        };
        assert_eq!(clears(I, L), x == 0, "col {x}");
        assert!(clears(L, I), "col {x}");
    }
    assert_eq!(conditional.holes, (0..10).collect::<Vec<_>>());
    assert_eq!(conditional.same_prefix_holes, conditional.holes);
    assert!(
        Schedule::new(200, 200, Some(0))
            .actionable(Some(a))
            .is_none()
    );
    v.packets.clear();
    v.delayed = vec![(4, 201)];
    assert!(rising_pc(&v).is_none());
    v.delayed.clear();
    v.packets = vec![2, 2];
    assert!(rising_pc(&v).is_none());
}

#[test]
fn column_and_fifo_cancellation_both_matter() {
    use Piece::*;
    let mut v = View {
        rotations: Default::default(),
        board: Board([1, 1, 1, 0, 0, 0, 0, 0, 0, 0]),
        queue: [I, J, S, T, L, Z],
        held: Some(O),
        chain: Chain::default(),
        bag: Default::default(),
        cadence: 200u32.into(),
        packets: vec![1],
        delayed: vec![],
    };
    // I fills four of the seven open cells. The down-facing J must
    // complete the old row and dip into the new hole with its right end.
    let c = rising_pc(&v).unwrap();
    assert_eq!(c.same_prefix_holes.len(), 1);
    assert_eq!((c.lock, c.rise, c.holes), (2, 1, vec![5, 9]));
    v.queue[1] = S;
    assert!(rising_pc(&v).unwrap().holes.is_empty());
    v.queue = [I, I, J, T, L, Z];
    v.board = Board([3, 3, 3, 1, 1, 1, 0, 0, 0, 0]);
    v.packets.clear();
    v.delayed = vec![(2, 200)];
    assert!(rising_pc(&v).unwrap().holes.is_empty());
    v.chain.streak = 2;
    // An initial single cancels one line before the other becomes due.
    let c = rising_pc(&v).unwrap();
    assert_eq!((c.lock, c.rise, c.holes), (3, 1, vec![5, 9]));
}
