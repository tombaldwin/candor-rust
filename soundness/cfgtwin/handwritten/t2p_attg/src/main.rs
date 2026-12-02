#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Shout { fn shout(&self); }
pub trait Mute { fn mute(&self) -> u8; }

pub struct PB; impl Shout for PB { fn shout(&self) {} }
pub struct PQ; impl Mute for PQ { fn mute(&self) -> u8 { 1 } }
#[fxdep_t2p_pm::loudify] pub struct B;    #[fxdep_t2p_pm::hushify] pub struct QB;
pub fn t2p_att_gen_s<T: Shout>(t: &T) { t.shout() }
pub fn t2p_att_gen_e(b: &B) { t2p_att_gen_s(b) }
pub fn t2p_att_gen_q<T: Mute>(t: &T) -> u8 { t.mute() }
pub fn t2p_att_gen_p(q: &QB) -> u8 { t2p_att_gen_q(q) }
pub fn t2p_att_dyn_e(b: &B) { let d: &dyn Shout = b; d.shout() }
pub fn t2p_att_dyn_p(q: &QB) -> u8 { let d: &dyn Mute = q; d.mute() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_att_gen_s" => { let _ = t2p_att_gen_s(&B); }
        "t2p_att_gen_e" => { let _ = t2p_att_gen_e(&B); }
        "t2p_att_gen_p" => { let _ = t2p_att_gen_p(&QB); }
        "t2p_att_dyn_e" => { let _ = t2p_att_dyn_e(&B); }
        "t2p_att_dyn_p" => { let _ = t2p_att_dyn_p(&QB); }
        _ => panic!("unknown probe"),
    }
}
