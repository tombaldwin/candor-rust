#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Shout { fn shout(&self); }
pub trait Mute { fn mute(&self) -> u8; }

pub struct PB; impl Shout for PB { fn shout(&self) {} }
#[fxdep_t2p_pm::loudify] pub struct B1;    #[fxdep_t2p_pm::hushify] pub struct QB1;
#[fxdep_t2p_pm::loudify] pub struct B2;    #[fxdep_t2p_pm::hushify] pub struct QB2;
#[fxdep_t2p_pm::loudify_drop] pub struct BD;  #[fxdep_t2p_pm::hushify_drop] pub struct QBD;
pub fn t2p_att_meth_e(b: &B1) { b.shout() }
pub fn t2p_att_meth_p(q: &QB1) -> u8 { q.mute() }
pub fn t2p_att_ufcs_e(b: &B2) { <B2 as Shout>::shout(b) }
pub fn t2p_att_ufcs_p(q: &QB2) -> u8 { <QB2 as Mute>::mute(q) }
pub fn t2p_att_type_e(b: BD) {}
pub fn t2p_att_type_p(b: QBD) {}

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_att_meth_e" => { let _ = t2p_att_meth_e(&B1); }
        "t2p_att_meth_p" => { let _ = t2p_att_meth_p(&QB1); }
        "t2p_att_ufcs_e" => { let _ = t2p_att_ufcs_e(&B2); }
        "t2p_att_ufcs_p" => { let _ = t2p_att_ufcs_p(&QB2); }
        "t2p_att_type_e" => { let _ = t2p_att_type_e(BD); }
        "t2p_att_type_p" => { let _ = t2p_att_type_p(QBD); }
        _ => panic!("unknown probe"),
    }
}
