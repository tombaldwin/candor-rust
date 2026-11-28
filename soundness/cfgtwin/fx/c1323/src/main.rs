#![allow(dead_code, unused_imports, clippy::all)]
pub fn r1323_e() { let h = fxdep_c1323::Handle; let inner = match h.inner() { Some(inner) => inner, None => return }; inner.queue(); }
pub fn r1323_q() { let h = fxdep_c1323::Handle; let inner = match h.inner() { Some(inner) => inner, None => return }; inner.calm(); }
pub fn r1323b_e() { let h = fxdep_c1323::Handle; if let Some(inner) = h.inner() { inner.queue(); } }
pub fn r1323b_q() { let h = fxdep_c1323::Handle; if let Some(inner) = h.inner() { inner.calm(); } }
fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "r1323_e" => r1323_e(),
        "r1323_q" => r1323_q(),
        "r1323b_e" => r1323b_e(),
        "r1323b_q" => r1323b_q(),
        _ => panic!(),
    }
}
