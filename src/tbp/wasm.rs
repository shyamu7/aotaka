//! One serialized message at a time. The dedicated worker copies UTF-8 into
//! this bounded buffer before invoking us and reads back the response in place.
use super::{Session, info};
use std::cell::RefCell;
const SIZE: usize = 64 * 1024;
fn initial_session() -> Session {
    let mut session = Session::default();
    if let Some(profile) = option_env!("TETRISBOT_WASM_WEIGHTS") {
        session.weights = crate::Weights::parse(profile).expect("invalid compiled profile");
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
