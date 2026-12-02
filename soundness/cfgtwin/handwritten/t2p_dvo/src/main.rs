#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Sneak { fn sneak(&self); }
pub trait Calm { fn calm(&self) -> u8; }

pub struct PS; impl Sneak for PS { fn sneak(&self) {} }
pub struct PC; impl Calm for PC { fn calm(&self) -> u8 { 1 } }
#[derive(fxdep_t2p_pm::Other)] pub struct C1;   #[derive(fxdep_t2p_pm::Other2)] pub struct Q1;
#[derive(fxdep_t2p_pm::Other)] pub struct C2;   #[derive(fxdep_t2p_pm::Other2)] pub struct Q2;
#[derive(fxdep_t2p_pm::Other)] pub struct C3;   #[derive(fxdep_t2p_pm::Other2)] pub struct Q3;
#[derive(fxdep_t2p_pm::Other)] pub struct C4;   #[derive(fxdep_t2p_pm::Other2)] pub struct Q4;
#[derive(fxdep_t2p_pm::Other)] pub struct C5;   #[derive(fxdep_t2p_pm::Other2)] pub struct Q5;
pub fn t2p_dvo_meth_e(c: &C1) { c.sneak() }
pub fn t2p_dvo_meth_p(q: &Q1) -> u8 { q.calm() }
pub fn t2p_dvo_ufcs_e(c: &C2) { <C2 as Sneak>::sneak(c) }
pub fn t2p_dvo_ufcs_p(q: &Q2) -> u8 { <Q2 as Calm>::calm(q) }
pub fn t2p_dvo_gen_s<T: Sneak>(t: &T) { t.sneak() }
pub fn t2p_dvo_gen_e(c: &C3) { t2p_dvo_gen_s(c) }
pub fn t2p_dvo_gen_q<T: Calm>(t: &T) -> u8 { t.calm() }
pub fn t2p_dvo_gen_p(q: &Q3) -> u8 { t2p_dvo_gen_q(q) }
pub fn t2p_dvo_dyn_e(c: &C4) { let d: &dyn Sneak = c; d.sneak() }
pub fn t2p_dvo_dyn_p(q: &Q4) -> u8 { let d: &dyn Calm = q; d.calm() }
pub fn t2p_dvo_impltrait_s(t: &impl Sneak) { t.sneak() }
pub fn t2p_dvo_impltrait_e(c: &C5) { t2p_dvo_impltrait_s(c) }
pub fn t2p_dvo_impltrait_q(t: &impl Calm) -> u8 { t.calm() }
pub fn t2p_dvo_impltrait_p(q: &Q5) -> u8 { t2p_dvo_impltrait_q(q) }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_dvo_meth_e" => { let _ = t2p_dvo_meth_e(&C1); }
        "t2p_dvo_meth_p" => { let _ = t2p_dvo_meth_p(&Q1); }
        "t2p_dvo_ufcs_e" => { let _ = t2p_dvo_ufcs_e(&C2); }
        "t2p_dvo_ufcs_p" => { let _ = t2p_dvo_ufcs_p(&Q2); }
        "t2p_dvo_gen_s" => { let _ = t2p_dvo_gen_s(&C3); }
        "t2p_dvo_gen_e" => { let _ = t2p_dvo_gen_e(&C3); }
        "t2p_dvo_gen_p" => { let _ = t2p_dvo_gen_p(&Q3); }
        "t2p_dvo_dyn_e" => { let _ = t2p_dvo_dyn_e(&C4); }
        "t2p_dvo_dyn_p" => { let _ = t2p_dvo_dyn_p(&Q4); }
        "t2p_dvo_impltrait_s" => { let _ = t2p_dvo_impltrait_s(&C5); }
        "t2p_dvo_impltrait_e" => { let _ = t2p_dvo_impltrait_e(&C5); }
        "t2p_dvo_impltrait_p" => { let _ = t2p_dvo_impltrait_p(&Q5); }
        _ => panic!("unknown probe"),
    }
}
