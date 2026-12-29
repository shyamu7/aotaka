//! The exceptional Cold Clear 279edd7 book targets, independently checked
//! with Solution Finder. See docs/jstris-rotations.md for scope and sources.
use super::*;
use Piece::*;

// Rows from the floor, bit 0 at the left. xy = 10*x + y. A proof ending
// in H uses the least permissive rotation set that can reach the cells.
// An empty proof denotes a grounded but unreachable goal in both sets.
struct Target(Piece, &'static [u16], [u8; 4], &'static str);

#[rustfmt::skip]
const CASES: &[Target] = &[
    Target(S, &[1007, 1015, 903, 967, 961, 195, 15], [14, 24, 25, 35], "LDDDDDDDDDDDDDCCDLLH"),
    Target(I, &[895, 575, 639, 543, 787, 775], [53, 63, 73, 83], "RRDDDDDDDDDDDDDDCDDCH"),
    Target(J, &[127, 255, 127, 255, 255], [72, 82, 91, 92], "RRRRDDDDDDDDDDDDDDDADDAH"),
    Target(O, &[639, 527, 15, 127], [41, 42, 51, 52], "RRRDDDDDDDDDDDDDDDDDDDLLLH"),
    Target(O, &[639, 575, 63, 127], [61, 62, 71, 72], "RRRDDDDDDDDDDDDDDDDDDDLH"),
    Target(O, &[895, 575, 639, 527, 15, 127], [43, 44, 53, 54], "RRRDDDDDDDDDDDDDDDDDLLLH"),
    Target(O, &[991, 903, 963, 771, 775], [22, 23, 32, 33], "LDDDDDDDDDDDDDDDDDDLH"),
    Target(S, &[1007, 903, 783, 783, 911], [63, 64, 72, 73], "RDDDDDDDDDDDDDDDDDCRH"),
    Target(T, &[127, 255, 127, 255, 255], [72, 81, 82, 83], "RRRDDDDDDDDDDDDDDDARDDDLH"),
    Target(T, &[127, 255, 127, 255, 255], [72, 81, 82, 92], "RRRDDDDDDDDDDDDDDDARDDAH"),
    Target(J, &[631, 560, 120], [11, 21, 30, 31], "LLLDDDDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[631, 624, 1016], [11, 21, 30, 31], "LLLDDDDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[631, 1008, 248], [11, 21, 30, 31], "LLLDDDDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[895, 767, 543, 783, 771], [62, 72, 81, 82], "RRDDDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[959, 895, 771, 899, 7], [52, 62, 71, 72], "RDDDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[959, 895, 775, 899, 3], [52, 62, 71, 72], "RDDDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[959, 895, 783, 911, 7], [52, 62, 71, 72], "RDDDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[975, 991, 961, 993], [32, 42, 51, 52], "LDDDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[1015, 1008, 1016], [11, 21, 30, 31], "LLLDDDDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[1016, 1014, 1008, 1016], [12, 22, 31, 32], "LLLDDDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[1017, 889, 768, 896], [52, 62, 71, 72], "RDDDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[1017, 891, 771, 897], [52, 62, 71, 72], "RDDDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[1017, 893, 780, 904], [52, 62, 71, 72], "RDDDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[1017, 895, 783, 905], [52, 62, 71, 72], "RDDDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[1019, 1009, 1017, 889, 768, 896], [54, 64, 73, 74], "RDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[1019, 1009, 1017, 891, 771, 897], [54, 64, 73, 74], "RDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[1019, 1009, 1017, 893, 780, 904], [54, 64, 73, 74], "RDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[1019, 1009, 1017, 895, 783, 905], [54, 64, 73, 74], "RDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[1019, 1011, 893, 768, 896], [53, 63, 72, 73], "RDDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[1019, 1011, 895, 771, 897], [53, 63, 72, 73], "RDDDDDDDDDDDDDDDDDRFH"),
    Target(J, &[767, 575, 831, 639], [61, 71, 80, 81], ""),
    Target(J, &[895, 767, 575, 771, 775], [62, 72, 81, 82], ""),
    Target(J, &[895, 767, 575, 799, 783], [62, 72, 81, 82], ""),
    Target(J, &[1019, 721, 217, 25, 48], [51, 52, 53, 63], ""),
    Target(J, &[1019, 1015, 1011, 1015, 721, 217, 25, 48], [54, 55, 56, 66], ""),
    Target(T, &[895, 895, 574, 632, 816, 48, 32], [62, 71, 72, 82], ""),
    Target(T, &[895, 895, 574, 632, 824, 60, 36], [62, 71, 72, 82], ""),
    Target(T, &[895, 895, 575, 633, 817, 49, 32], [62, 71, 72, 82], ""),
    Target(T, &[895, 959, 799, 319, 120], [52, 61, 62, 72], ""),
    Target(T, &[895, 959, 799, 319, 123, 3], [52, 61, 62, 72], ""),
    Target(T, &[895, 959, 799, 319, 124, 12, 8], [52, 61, 62, 72], ""),
    Target(T, &[895, 959, 799, 319, 127, 15, 8], [52, 61, 62, 72], ""),
    Target(T, &[895, 959, 799, 831, 888, 256], [52, 61, 62, 72], ""),
    Target(T, &[895, 959, 799, 831, 891, 259], [52, 61, 62, 72], ""),
];

fn mirror(piece: Piece) -> Piece {
    match piece {
        J => L,
        L => J,
        S => Z,
        Z => S,
        _ => piece,
    }
}

#[test]
fn overhead_entries_in_the_opening_corpus() {
    let mut groups = [0; 3];
    let mut needed = [0; 3];
    for &Target(kind, rows, goal, proof) in CASES {
        let mut b = Board::default();
        for (y, &row) in rows.iter().enumerate() {
            for (x, col) in b.0.iter_mut().enumerate() {
                *col |= u64::from(row >> x & 1) << y;
            }
        }
        let mut target = goal.map(|n| (n / 10, n % 10));
        target.sort_unstable();
        if !proof.is_empty() {
            let witness = replay(&b, kind, proof).expect(proof);
            assert_eq!(witness.cells, target);
        }
        // The lone I entry had no reflected partner in the source list.
        for p in [Some(kind), (kind != I).then(|| mirror(kind))]
            .into_iter()
            .flatten()
        {
            let can_reach = |out: &Outcomes| out.iter().any(|(cells, _)| cells == &target);
            let mut group = 0;
            for rotations in [Rotations::Quarter, Rotations::Jstris180] {
                let expected = reference_with(&b, p, rotations);
                let moves = rotations.generate(&b, p);
                let roots: Outcomes = moves.iter().map(|m| (m.cells, m.spin)).collect();
                let mut later = Outcomes::new();
                rotations.for_each_lock(&b, p, |cells, spin| {
                    later.insert((cells, spin));
                });
                assert_eq!(roots, expected);
                assert_eq!(later, expected);
                let reachable = !proof.is_empty()
                    && (rotations == Rotations::Jstris180 || !proof.contains('F'));
                assert_eq!(can_reach(&roots), reachable, "{p:?} {target:?}");
                group += usize::from(reachable);
                for m in moves.iter().filter(|m| m.cells == target) {
                    assert_eq!(replay(&b, p, &m.path).as_ref(), Some(m));
                    let (mut judge, mut search) = (b, b);
                    let lines = judge.judge(m).unwrap();
                    assert_eq!(search.lock(m), lines);
                    assert_eq!(judge, search);
                    if p == T {
                        eprintln!(
                            "T book {rotations:?} {target:?} {:?} {lines} {}",
                            m.spin, m.path
                        );
                    }
                }
            }
            groups[group] += 1;
            if group > 0 {
                for (i, key) in [b'A', b'C', b'F'].into_iter().enumerate() {
                    let expected = reference_omitting(&b, p, Rotations::Jstris180, key);
                    let actual: Outcomes = Rotations::Jstris180
                        .omitting(&b, p, key)
                        .into_iter()
                        .map(|m| (m.cells, m.spin))
                        .collect();
                    assert_eq!(actual, expected);
                    needed[i] += usize::from(!can_reach(&expected));
                }
            }
            b.0.reverse();
            for (x, _) in &mut target {
                *x = 9 - *x;
            }
            target.sort_unstable();
        }
    }
    eprintln!("Book targets unreachable/half-only/both {groups:?}, necessary A/C/F {needed:?}");
    assert_eq!(groups, [28, 40, 19]);
    assert_eq!(needed[2], 40);
}
