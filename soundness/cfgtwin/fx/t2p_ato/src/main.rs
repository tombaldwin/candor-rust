#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Shout { fn shout(&self); }
pub trait Mute { fn mute(&self) -> u8; }

pub struct B; pub struct QB;
#[fxdep_t2p_pm::loudify_b(B)] const K: u8 = 1;
#[fxdep_t2p_pm::hushify_b(QB)] const KQ: u8 = 1;
pub fn t2p_ato_meth_e(b: &B) { b.shout() }
pub fn t2p_ato_meth_p(q: &QB) -> u8 { q.mute() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_ato_meth_e" => { let _ = t2p_ato_meth_e(&B); }
        "t2p_ato_meth_p" => { let _ = t2p_ato_meth_p(&QB); }
        _ => panic!("unknown probe"),
    }
}
