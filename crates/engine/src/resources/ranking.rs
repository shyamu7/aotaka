//! Bounded continuation of imported diagrams with optional game-local path checks.
//! KasugAI 15b8bae opening.rs (skipped_form, continue_rate), Cold Clear 279edd7
//! opening-book/src/builder.rs. No hidden draws or upstream numerical scores.
use super::{Bag, Board, Hint, Piece, TD_SECTIONS, entries};
use crate::preview;
use std::cmp::Reverse;

static LINKS: &[[u8; 7]] = include_bytes!(concat!(env!("OUT_DIR"), "/variants.bin"))
    .as_chunks::<7>()
    .0;

fn links(index: usize) -> impl Iterator<Item = (usize, bool)> {
    let key = (index as u32).to_be_bytes();
    let first = LINKS.partition_point(|row| row[..4] < key[..]);
    LINKS[first..]
        .iter()
        .take_while(move |row| row[..4] == key)
        .map(|row| (u16::from_be_bytes([row[4], row[5]]) as usize, row[6] != 0))
}

fn excludes(spec: &str, (family, section): (&str, &str)) -> bool {
    spec.split_once(':').is_some_and(|(name, part)| {
        name == family && !part.trim().is_empty() && section.contains(part)
    })
}

/// A configured exclusion must identify at least one compiled TD section.
pub fn valid_exclusion(spec: &str) -> bool {
    TD_SECTIONS.iter().any(|&form| excludes(spec, form))
}

type Validator<'a> = dyn FnMut(&[Hint], &Board, &Hint, &[Piece]) -> bool + 'a;

#[derive(Default)]
struct Gate<'a> {
    validate: Option<&'a mut Validator<'a>>,
    reversed: bool,
    prefix: Vec<Hint>,
    queue: Vec<Piece>,
}
impl Gate<'_> {
    fn local(&self, h: Hint) -> Hint {
        if self.reversed { unmirror(h) } else { h }
    }

    fn accepts(&mut self, mut board: Board, h: Hint) -> bool {
        let h = self.local(h);
        if self.reversed {
            board.0.reverse()
        }
        self.validate
            .as_mut()
            .is_none_or(|f| f(&self.prefix, &board, &h, &self.queue))
    }
}

#[derive(Clone, Copy)]
struct Line<'a> {
    board: Board,
    held: Option<Piece>,
    visible: &'a [Piece],
    after: Bag,
}

impl Line<'_> {
    fn place(mut self, hint: Hint) -> Self {
        let d = preview::draw(self.visible, self.held, hint.hold).expect("book checked Hold");
        debug_assert_eq!(d.piece, hint.piece);
        self.board.lock_cells(&hint.cells);
        self.held = d.stored;
        self.visible = &self.visible[d.consumed..];
        self
    }

    // Only same-form edges may continue a TD branch. A terminal TD edge
    // completes this stage even when the next diagram is absent. For CC,
    // match by family, exact compacted board, and remaining hand each time.
    fn progress(
        self,
        root: Hint,
        form: Option<usize>,
        depth: usize,
        remaining: &mut usize,
        gate: &mut Gate<'_>,
    ) -> Option<usize> {
        if depth == 0 || self.board == Board::default() {
            return Some(depth);
        }
        *remaining = remaining.checked_sub(1)?;
        let mut best = 0;
        for (idx, h) in entries(&self.board, self.held, self.visible, self.after, None) {
            if h.source != root.source || h.pc && !root.pc {
                continue;
            }
            let mut done = false;
            if let Some(id) = form {
                let Some((_, complete)) = links(idx).find(|&(k, _)| k == id) else {
                    continue;
                };
                done = complete;
            }
            if !gate.accepts(self.board, h) {
                continue;
            }
            if done {
                return Some(depth);
            }
            gate.prefix.push(gate.local(h));
            let value = 1 + self
                .place(h)
                .progress(root, form, depth - 1, remaining, gate)?;
            gate.prefix.pop();
            best = best.max(value);
            if best == depth {
                break;
            }
        }
        Some(best)
    }
}

pub(super) fn starts_dpc(held: Option<Piece>, visible: &[Piece], after: Bag) -> bool {
    let board = Board::default();
    let Some([super::book_format::ALL, extra]) = super::current_hand(held, visible, after) else {
        return false;
    };
    if !extra.is_power_of_two() {
        return false;
    }
    let line = Line {
        board,
        held,
        visible,
        after,
    };
    entries(&board, held, visible, after, None)
        .into_iter()
        .any(|(_, h)| {
            h.source == "cc-dpc"
                && line
                    .place(h)
                    .progress(h, None, 1, &mut 1, &mut Gate::default())
                    == Some(1)
        })
}

// Each root is always drawn from the actual observed queue. Extra blocks only
// rank the continuations, in equal-weight order without replacement.
fn scores(
    current: Line<'_>,
    roots: &[(usize, Hint)],
    blocked: &[bool],
    depth: usize,
    mut budget: usize,
) -> Option<Vec<(usize, usize)>> {
    score_lines(
        current,
        roots,
        blocked,
        depth,
        &mut budget,
        1,
        &mut Gate::default(),
    )
}

fn score_lines(
    current: Line<'_>,
    roots: &[(usize, Hint)],
    blocked: &[bool],
    depth: usize,
    budget: &mut usize,
    reveal_limit: usize,
    gate: &mut Gate<'_>,
) -> Option<Vec<(usize, usize)>> {
    let mut outputs = vec![(0, 0); roots.len()];
    if roots.is_empty() || depth == 0 {
        return Some(outputs);
    }
    let known = preview::horizon(current.visible, current.held, usize::MAX);
    let need = (depth + 1).saturating_sub(known).min(reveal_limit);
    let visit = |visible: &[Piece], after: Bag| {
        if gate.validate.is_some() {
            gate.queue.clear();
            gate.queue.extend(
                visible
                    .iter()
                    .copied()
                    .map(|p| if gate.reversed { reflect(p) } else { p }),
            );
        }
        let line = Line {
            visible,
            after,
            ..current
        };
        for (&(idx, root), total) in roots.iter().zip(&mut outputs) {
            gate.prefix.push(gate.local(root));
            let child = line.place(root);
            let mut best = 0;
            if root.source.starts_with("ka-") {
                for (id, done) in links(idx).filter(|&(id, _)| !blocked[id]) {
                    if done {
                        best = depth;
                    } else {
                        best = best.max(child.progress(root, Some(id), depth, budget, gate)?);
                    }
                    if best == depth {
                        break;
                    }
                }
            } else {
                best = child.progress(root, None, depth, budget, gate)?;
            }
            gate.prefix.pop();
            total.0 += usize::from(best == depth);
            total.1 += best;
        }
        Some(())
    };
    let missing = if current.after == Bag::default() {
        0
    } else {
        need
    };
    super::suffixes(current.visible, current.after, missing, visit)?;
    Some(outputs)
}

/// Stable priority by explicit family order, then number of possible suffixes
/// reaching the requested depth or finishing a diagram, then total progress.
/// On budget exhaustion discard *all* partial rankings. Exclusions still apply.
pub fn ranked_opening_hints(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    after: Bag,
    allowed: Option<&[String]>,
    excluded: &[String],
    lookahead: usize,
) -> Vec<Hint> {
    let mut roots = entries(board, held, visible, after, allowed);
    if roots.is_empty() {
        return Vec::new();
    }
    let priority = |h: &Hint| allowed.and_then(|names| names.iter().position(|s| s == h.source));
    if allowed.is_some() {
        roots.sort_by_key(|(_, h)| priority(h));
    }
    let blocked = if excluded.is_empty() && lookahead == 0 {
        Vec::new()
    } else {
        TD_SECTIONS
            .iter()
            .map(|&form| excluded.iter().any(|s| excludes(s, form)))
            .collect::<Vec<_>>()
    };
    if !excluded.is_empty() {
        roots.retain(|(idx, h)| {
            !h.source.starts_with("ka-") || links(*idx).any(|(id, _)| !blocked[id])
        });
    }
    let line = Line {
        board: *board,
        held,
        visible,
        after,
    };
    if lookahead != 0
        && roots.len() > 1
        && let Some(scores) = scores(line, &roots, &blocked, lookahead.min(6), 8192)
    {
        let mut pairs: Vec<_> = roots.into_iter().zip(scores).collect();
        pairs.sort_by_key(|((_, h), score)| (priority(h), Reverse(*score)));
        return pairs.into_iter().map(|((_, h), _)| h).collect();
    }
    roots.into_iter().map(|(_, h)| h).collect()
}

fn reflect(p: Piece) -> Piece {
    match p {
        Piece::J => Piece::L,
        Piece::L => Piece::J,
        Piece::Z => Piece::S,
        Piece::S => Piece::Z,
        p => p,
    }
}

fn unmirror(mut h: Hint) -> Hint {
    h.piece = reflect(h.piece);
    for (x, _) in &mut h.cells {
        *x = 9 - *x;
    }
    h.cells.sort_unstable();
    h
}

/// Rank native and reflected diagrams. Mirror the complete observation first,
/// then restore hints to local coordinates before the game verifies them.
pub fn mirrored_opening_hints(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    after: Bag,
    allowed: Option<&[String]>,
    excluded: &[String],
    lookahead: usize,
) -> Vec<Hint> {
    lookup(
        board, held, visible, after, allowed, excluded, lookahead, None,
    )
}

/// Validate each diagram edge with the local rules. This board-only version
/// shares reachability answers across equivalent histories and bag suffixes.
#[allow(clippy::too_many_arguments)]
pub fn checked_opening_hints(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    after: Bag,
    allowed: Option<&[String]>,
    excluded: &[String],
    lookahead: usize,
    mut check: impl FnMut(&Board, &Hint) -> bool,
) -> Vec<Hint> {
    let mut memo = std::collections::HashMap::new();
    checked_opening_lines(
        board,
        held,
        visible,
        after,
        allowed,
        excluded,
        lookahead,
        |_, b, h, _| *memo.entry((*b, *h)).or_insert_with(|| check(b, h)),
    )
}

/// Supply the ordered local prefix for timing-sensitive checks. A legal
/// first move stays eligible when a continuation fails but receives no
/// credit for the unreachable suffix. The fourth argument starts at the
/// root. Only non-root checks can receive hypothetical draws, and the
/// returned first moves are always derived from the actual observation.
#[allow(clippy::too_many_arguments)]
pub fn checked_opening_lines(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    after: Bag,
    allowed: Option<&[String]>,
    excluded: &[String],
    lookahead: usize,
    mut check: impl FnMut(&[Hint], &Board, &Hint, &[Piece]) -> bool,
) -> Vec<Hint> {
    lookup(
        board,
        held,
        visible,
        after,
        allowed,
        excluded,
        lookahead,
        Some(&mut check),
    )
}

#[allow(clippy::too_many_arguments)]
fn lookup<'a>(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    after: Bag,
    allowed: Option<&[String]>,
    excluded: &[String],
    lookahead: usize,
    validate: Option<&'a mut Validator<'a>>,
) -> Vec<Hint> {
    let mut gate = Gate {
        validate,
        queue: visible.to_vec(),
        ..Default::default()
    };
    // CC includes both orientations at build time. Only optional TD data
    // needs a reverse lookup. Never reflect a previously accepted local
    // action without also reflecting its board, hand, queue and whole bag.
    let after = super::known_bag(visible, after);
    let direct = Line {
        board: *board,
        held,
        visible,
        after,
    };
    let mut flipped = *board;
    flipped.0.reverse();
    let q = visible.iter().copied().map(reflect).collect::<Vec<_>>();
    let reverse = Line {
        board: flipped,
        held: held.map(reflect),
        visible: &q,
        after: Bag::remaining(&after.draws().map(reflect).collect::<Vec<_>>()),
    };
    let blocked = TD_SECTIONS
        .iter()
        .map(|&form| excluded.iter().any(|s| excludes(s, form)))
        .collect::<Vec<_>>();
    let eligible = |line: Line<'_>, mirrored: bool| {
        let mut roots = entries(&line.board, line.held, line.visible, line.after, allowed);
        roots.retain(|(idx, h)| {
            if h.source.starts_with("ka-") {
                links(*idx).any(|(id, _)| !blocked[id])
            } else {
                !mirrored
            }
        });
        roots
    };
    let mut native = eligible(direct, false);
    native.retain(|(_, h)| gate.accepts(direct.board, *h));
    let mut reversed = if blocked.is_empty() {
        Vec::new()
    } else {
        eligible(reverse, true)
    };
    gate.reversed = true;
    reversed.retain(|(_, h)| gate.accepts(reverse.board, *h));
    let mut candidates = native
        .iter()
        .map(|&(_, h)| h)
        .chain(reversed.iter().map(|&(_, h)| unmirror(h)))
        .collect::<Vec<_>>();
    let priority = |h: &Hint| allowed.and_then(|names| names.iter().position(|s| s == h.source));
    if lookahead != 0 && candidates.len() > 1 {
        // Compare both orientations with identical visibility and a shared
        // work cap. On truncation, never privilege the side examined first.
        let mut budget = 8192;
        let mut evaluate = |line, roots: &[_], rev| {
            gate.reversed = rev;
            score_lines(
                line,
                roots,
                &blocked,
                lookahead.min(6),
                &mut budget,
                2,
                &mut gate,
            )
        };
        if let Some(left) = evaluate(direct, &native, false)
            && let Some(right) = evaluate(reverse, &reversed, true)
        {
            let mut pairs = candidates
                .into_iter()
                .zip(left.into_iter().chain(right))
                .collect::<Vec<_>>();
            pairs.sort_by_key(|(h, s)| (priority(h), Reverse(*s)));
            candidates = pairs.into_iter().map(|(h, _)| h).collect();
        }
    }
    if allowed.is_some() {
        candidates.sort_by_key(priority);
    }
    let mut dedup = Vec::new();
    for hint in candidates {
        if !dedup.contains(&hint) {
            dedup.push(hint);
        }
    }
    dedup
}

#[cfg(test)]
mod tests {
    use super::*;
    use Piece::*;
    const QUEUE: &[Piece] = &[I, O, T, J, L, S];

    #[test]
    fn rank_visible_continuations_without_overriding_the_family_list() {
        let board = Board::default();
        let rest = Bag::remaining(&[Z]);
        let lookup = |names: &[String], depth| {
            ranked_opening_hints(&board, None, QUEUE, rest, Some(names), &[], depth)
        };
        let names = ["cc-bt-loop".to_string()];
        let plain = lookup(&names, 0);
        let ranked = lookup(&names, 3);
        assert_eq!(plain.len(), 5);
        assert_eq!(ranked[0], plain[1]);
        assert_eq!(ranked[3], plain[0]);
        assert!(ranked.iter().all(|h| plain.contains(h)));
        let list = ["cc-ajanba-tki".to_string(), names[0].clone()];
        assert_eq!(lookup(&list, 3)[0].source, list[0]);

        let line = Line {
            board,
            held: None,
            visible: QUEUE,
            after: rest,
        };
        let roots = entries(&board, None, QUEUE, rest, Some(&names));
        assert_eq!(
            scores(line, &roots, &[], 3, 8192).unwrap()[..2],
            [(0, 1), (1, 3)]
        );
        // Do not publish partial results when only the first move was scored.
        assert!(scores(line, &roots, &[], 3, 2).is_none());
        assert!(
            ranked_opening_hints(&board, None, QUEUE, Bag::default(), Some(&names), &[], 3)
                .is_empty()
        );
    }

    #[test]
    fn unreachable_suffix_cannot_promote_an_otherwise_legal_root() {
        let board = Board::default();
        let names = ["cc-bt-loop".to_string()];
        let bag = Bag::remaining(&[Z]);
        let best = mirrored_opening_hints(&board, None, QUEUE, bag, Some(&names), &[], 3);
        assert!(best.len() > 1);
        let mut examined = 0;
        let checked = checked_opening_lines(
            &board,
            None,
            QUEUE,
            bag,
            Some(&names),
            &[],
            3,
            |prefix, local, h, q| {
                if prefix.is_empty() {
                    assert_eq!(q, QUEUE);
                }
                let mut b = board;
                let mut held = None;
                let mut cursor = 0;
                for step in prefix {
                    let draw = preview::draw(&q[cursor..], held, step.hold).unwrap();
                    assert_eq!(draw.piece, step.piece);
                    b.lock_cells(&step.cells);
                    held = draw.stored;
                    cursor += draw.consumed;
                }
                assert_eq!(&b, local);
                assert_eq!(
                    preview::draw(&q[cursor..], held, h.hold).unwrap().piece,
                    h.piece
                );
                if prefix.first() == best.first() {
                    examined += 1;
                    return false;
                }
                true
            },
        );
        assert!(examined > 0);
        assert_ne!(checked[0], best[0]);
        assert_eq!(checked.len(), best.len());
        assert!(
            checked_opening_hints(&board, None, QUEUE, bag, Some(&names), &[], 3, |_, _| false)
                .is_empty()
        );
    }

    #[test]
    fn suffixes_do_not_supply_the_first_move() {
        let board = Board::default();
        let names = ["cc-bt-loop".to_string()];
        let rest = Bag::remaining(&[O, T, J, L, S, Z]);
        let visible = &[I];
        let line = Line {
            board,
            held: None,
            visible,
            after: rest,
        };
        let roots = entries(&board, None, visible, rest, Some(&names));
        let counts = scores(line, &roots, &[], 1, 8192).unwrap();
        assert!(counts.iter().any(|&(n, _)| (1..6).contains(&n)));
        let ranked = ranked_opening_hints(&board, None, visible, rest, Some(&names), &[], 1);
        assert!(ranked.iter().all(|h| !h.hold && h.piece == I));
    }

    #[test]
    fn td_exclusion_preserves_other_forms_and_rechecks_supply() {
        assert!(!valid_exclusion("ka-kuromitsu:"));
        assert!(!valid_exclusion("cc-bt-loop:anything"));
        if super::super::KASUGAI_SHA256
            != Some("68d9b054085706a71ca514b1e7e43e196d625dc12d1640d0d058e24310759ba0")
        {
            return;
        }
        let names = ["ka-kuromitsu".to_string()];
        let compromise = "ka-kuromitsu:妥協形2".to_string();
        assert!(valid_exclusion(&compromise));
        let lookup = |excluded: &[String], after, depth| {
            ranked_opening_hints(
                &Board::default(),
                None,
                QUEUE,
                after,
                Some(&names),
                excluded,
                depth,
            )
        };
        let bag = Bag::remaining(&[Z]);
        let plain = lookup(&[], bag, 0);
        assert_eq!(plain.len(), 6);
        assert_eq!(lookup(&[compromise], bag, 6)[0], plain[1]);
        assert!(lookup(&["ka-kuromitsu:1巡目".to_string()], bag, 6).is_empty());
        // Unknown remainder must not invent the last Z.
        let roots = entries(&Board::default(), None, QUEUE, Bag::default(), Some(&names));
        let line = Line {
            board: Board::default(),
            held: None,
            visible: QUEUE,
            after: Bag::default(),
        };
        let blocked = vec![false; TD_SECTIONS.len()];
        assert!(
            scores(line, &roots, &blocked, 6, 8192)
                .unwrap()
                .iter()
                .all(|&(n, _)| n == 0)
        );
    }
    #[test]
    fn book_double_reveal_is_a_complete_cross_bag_comparison() {
        let rest = Bag::remaining(&[Z]);
        let names = ["cc-bt-loop".to_string()];
        let q = Line {
            board: Board::default(),
            held: None,
            visible: QUEUE,
            after: rest,
        };
        let roots = entries(&q.board, q.held, q.visible, q.after, Some(&names));
        let tried = score_lines(q, &roots, &[], 6, &mut 8192, 2, &mut Gate::default()).unwrap();
        // Z is forced. The subsequent bag is full, including another Z.
        let mut expected = vec![(0, 0); roots.len()];
        for p in Bag::FULL.draws() {
            let mut expanded = QUEUE.to_vec();
            expanded.extend([Z, p]);
            let mut remaining = Bag::FULL;
            remaining.reveal(p);
            let actual = Line {
                visible: &expanded,
                after: remaining,
                ..q
            };
            for (pair, v) in expected
                .iter_mut()
                .zip(scores(actual, &roots, &[], 6, 8192).unwrap())
            {
                pair.0 += v.0;
                pair.1 += v.1;
            }
        }
        assert_eq!(tried, expected);
        assert!(expected.iter().any(|x| x.1 > 0));
        assert!(score_lines(q, &roots, &[], 6, &mut 2, 2, &mut Gate::default()).is_none());
        let mirrored = mirrored_opening_hints(&q.board, None, QUEUE, rest, Some(&names), &[], 6);
        assert_eq!(mirrored.len(), roots.len());
        assert!(mirrored.iter().all(|h| roots.iter().any(|(_, r)| r == h)));
        for h in mirrored {
            assert_eq!(unmirror(unmirror(h)), h);
        }
        let ordered = ["cc-ajanba-tki".to_string(), names[0].clone()];
        assert_eq!(
            mirrored_opening_hints(&q.board, None, QUEUE, rest, Some(&ordered), &[], 6)[0].source,
            ordered[0]
        );
        assert!(
            mirrored_opening_hints(&q.board, None, QUEUE, Bag::default(), Some(&names), &[], 6)
                .is_empty()
        );
    }

    #[test]
    fn mirrored_td_keeps_section_and_hold_constraints() {
        if super::super::KASUGAI_SHA256
            != Some("68d9b054085706a71ca514b1e7e43e196d625dc12d1640d0d058e24310759ba0")
        {
            return;
        }
        let only = ["ka-kuromitsu".to_string()];
        let b = Board::default();
        let lookup = |q: &[Piece], held, excluded: &[String]| {
            mirrored_opening_hints(&b, held, q, Bag::default(), Some(&only), excluded, 3)
        };
        let skip = ["ka-kuromitsu:1巡目".to_string()];
        let mut verified = 0;
        for p in Bag::FULL.draws() {
            let q = [p];
            let h = lookup(&q, None, &[]);
            let other = lookup(&[reflect(p)], None, &[]);
            let checked = checked_opening_lines(
                &b,
                None,
                &q,
                Bag::default(),
                Some(&only),
                &[],
                3,
                |prefix, local, next, visible| {
                    assert_eq!(local, &b);
                    assert!(prefix.is_empty());
                    assert_eq!(visible, q);
                    assert_eq!(next.piece, p);
                    true
                },
            );
            assert_eq!(checked, h);
            assert!(lookup(&q, None, &skip).is_empty());
            assert_eq!(h.len(), other.len());
            for (i, &item) in h.iter().enumerate() {
                assert!(!h[..i].contains(&item));
                assert_eq!(item.piece, p);
                assert!(!item.hold);
                assert!(other.contains(&unmirror(item)));
                let active = if p == J { L } else { J };
                let held = lookup(&[active], Some(p), &[]);
                assert!(held.contains(&Hint { hold: true, ..item }));
                verified += 1;
            }
        }
        assert!(verified > 0);
        assert!(
            mirrored_opening_hints(&b, None, QUEUE, Bag::remaining(&[Z]), Some(&[]), &[], 3)
                .is_empty()
        );
    }
}
