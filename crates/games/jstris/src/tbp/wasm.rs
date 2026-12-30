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
            let Some(reply) = BOT.with_borrow_mut(|session| session.handle(&msg)) else {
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
