//! One serialized message at a time. The dedicated worker copies UTF-8 into
//! this bounded buffer before invoking us and reads back the response in place.
use super::{Session, info};
use std::cell::RefCell;
const SIZE: usize = 64 * 1024;
fn initial_session() -> Session {
    let mut session = Session::default();
    if let Some(profile) = option_env!("AOTAKA_WASM_WEIGHTS") {
        session.weights = crate::Weights::parse(profile).expect("invalid compiled profile");
    }
    if let Some(config) = option_env!("AOTAKA_WASM_POLICY") {
        let policy = serde_json::from_str(config).expect("invalid compiled Jstris policy");
        session.configured = Some(
            crate::configured::Seat::protocol(policy, session.weights)
                .expect("unsupported compiled Jstris policy"),
        );
    }
    session
}

thread_local! {
    static IO:RefCell<[u8;SIZE]>=const {RefCell::new([0;SIZE])};
    static BOT:RefCell<Session>=RefCell::new(initial_session());
}

#[unsafe(no_mangle)]
pub extern "C" fn tbp_ptr() -> *mut u8 {
    IO.with(|buf| buf.as_ptr().cast())
}

#[unsafe(no_mangle)]
pub extern "C" fn tbp_capacity() -> usize {
    SIZE
}

#[unsafe(no_mangle)]
pub extern "C" fn tbp_dispatch(size: usize) -> i32 {
    dispatch(size, Session::handle)
}

fn dispatch(
    size: usize,
    handle: impl FnOnce(&mut Session, &serde_json::Value) -> Option<serde_json::Value>,
) -> i32 {
    if size > SIZE {
        return -1;
    }
    IO.with_borrow_mut(|buf| {
        let reply = if size == 0 {
            info()
        } else {
            let Ok(msg) = serde_json::from_slice(&buf[..size]) else {
                return -1;
            };
            let Some(reply) = BOT.with_borrow_mut(|session| handle(session, &msg)) else {
                return 0;
            };
            reply
        };
        let mut dst = &mut buf[..];
        if serde_json::to_writer(&mut dst, &reply).is_err() {
            return -1;
        }
        (SIZE - dst.len()) as i32
    })
}

// Cooperative slices on the dedicated worker. Yield to play/stop/suggest
// between slices. Any state-changing message invalidates the tree.
#[unsafe(no_mangle)]
pub extern "C" fn tbp_ponder() -> bool {
    use super::{Planner, Style, search};
    BOT.with_borrow_mut(|s| {
        if s.configured.is_some() {
            return false;
        }
        if s.active.is_none() {
            let Some((me, enemy)) = s.observation.clone() else {
                return false;
            };
            let mut p = Planner::new(Style::Nnue, s.weights);
            p.turns = s.locks;
            let Ok(seed) = p.choose(me.clone(), enemy.clone(), None) else {
                return false;
            };
            let tree =
                search::tree::Tree::new(&me, enemy.as_ref(), s.enemy_offset, &seed, s.weights);
            s.active = Some((tree, seed, p.info.0, p.info.1));
        }
        let tree = &mut s.active.as_mut().unwrap().0;
        for _ in 0..16 {
            tree.step();
        }
        true
    })
}

// Bind once before the first start. Frozen Workers never embed this second
// profile and TBP suggestions cannot override a bound seat's policy.
#[unsafe(no_mangle)]
pub extern "C" fn tbp_adaptive(lane: usize, count: usize) -> bool {
    use aotaka_engine::policy::{Policy, Visibility};
    let Some(raw) = option_env!("AOTAKA_ADAPTIVE_POLICY") else {
        return false;
    };
    if lane >= count || count > 6 {
        return false;
    }
    BOT.with_borrow_mut(|session| {
        if session.started || session.configured.is_some() {
            return false;
        }
        let Ok(mut policy) = serde_json::from_str::<Policy>(raw) else {
            return false;
        };
        policy.visibility = Visibility::Both;
        policy.opponent.enabled = true;
        if count > 1 {
            policy.search.width = 48;
        }
        let Ok(mut seat) = crate::configured::Seat::protocol(policy, session.weights) else {
            return false;
        };
        seat.partition(lane, count);
        session.configured = Some(seat);
        true
    })
}

// Only built-in adaptive replicas can request a wider pass. Do not let
// a TBP field change a frozen profile, or inherit a narrower proposal.
#[unsafe(no_mangle)]
pub extern "C" fn tbp_widen(width: usize) -> bool {
    if !matches!(width, 48 | 128 | 256) {
        return false;
    }
    BOT.with_borrow_mut(|session| {
        let Some(seat) = session.configured.as_mut().filter(|s| s.is_replica()) else {
            return false;
        };
        if seat.policy.search.width != width {
            seat.invalidate();
            seat.policy.search.width = width;
        }
        true
    })
}

// Judge both nominees against the coordinator's own snapshot. Never play
// either move here: a later TBP play is the only commitment.
#[unsafe(no_mangle)]
pub extern "C" fn tbp_review(size: usize) -> i32 {
    dispatch(size, |session, msg| {
        use super::GameAdapter;
        let pos = session.state.as_ref()?;
        let me = session.observe(msg).ok()?.me;
        let pending = me.due() + me.delayed.iter().map(|&(n, _)| u32::from(n)).sum::<u32>();
        let [plan, spin] = msg["nominees"].as_array()?.as_slice() else {
            return None;
        };
        Some(serde_json::json!({
            "plan": judge(pos, plan, me.due(), pending),
            "spin": judge(pos, spin, me.due(), pending)
        }))
    })
}

fn judge(
    pos: &super::Position,
    mv: &serde_json::Value,
    due: u32,
    pending: u32,
) -> Option<serde_json::Value> {
    use super::{Board, legal_move, moves};
    let (swap, landing) = legal_move(
        mv,
        &pos.board,
        &pos.queue,
        pos.held,
        moves::Rotations::Quarter,
    )?;
    let mut board = pos.board;
    let rows = board.lock_rows(&landing.cells);
    let lines = rows.count_ones();
    let pc = board == Board::default();
    let mut chain = pos.chain;
    let raw = u32::from(chain.score(lines as u8, landing.spin, pc).total());
    let rise = if lines == 0 { due } else { 0 };
    let next = *pos.queue.get(1 + usize::from(swap && pos.held.is_none()))?;
    if rise > 20 || board.0.iter().any(|c| c >> (40 - rise) != 0) {
        return None;
    }
    // Insertions are below spawn. Their hidden holes cannot be used.
    let shifted = Board(board.0.map(|c| c << rise));
    if !moves::can_spawn(&shifted, next) {
        return None;
    }
    let center = shifted.0[3..7]
        .iter()
        .map(|c| 64 - c.leading_zeros())
        .max()?;
    let cancelled = raw.min(pending);
    Some(serde_json::json!({
        "lines":lines,"pc":pc,"center":center,"rise":rise,
        "dug":(rows & pos.garbage).count_ones(),"cancelled":cancelled,"sent":raw-cancelled,
        "danger":center + pending.saturating_sub(cancelled + rise),
        "action":format!("{}{}", if swap { 'S' } else { 'P' }, landing.path)
    }))
}
