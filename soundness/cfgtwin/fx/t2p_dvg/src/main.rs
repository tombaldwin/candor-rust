#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Go { fn go(&self); }
pub trait Gq { fn gq(&self); }

pub struct PL; impl Go for PL { fn go(&self) {} }
pub struct PQ; impl Gq for PQ { fn gq(&self) {} }
#[derive(fxdep_t2p_pm::Go)] pub struct A;   #[derive(fxdep_t2p_pm::Gq)] pub struct Q;
pub fn g<T: Go>(t: &T) { t.go() }
pub fn gq<T: Gq>(t: &T) { t.gq() }
pub fn t2p_dv_gen_e(a: &A) { g(a) }
pub fn t2p_dv_gen_p(q: &Q) { gq(q) }
pub fn t2p_dv_dyn_e(a: &A) { let d: &dyn Go = a; d.go() }
pub fn t2p_dv_dyn_p(q: &Q) { let d: &dyn Gq = q; d.gq() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_dv_gen_e" => { let _ = t2p_dv_gen_e(&A); }
        "t2p_dv_gen_p" => { let _ = t2p_dv_gen_p(&Q); }
        "t2p_dv_dyn_e" => { let _ = t2p_dv_dyn_e(&A); }
        "t2p_dv_dyn_p" => { let _ = t2p_dv_dyn_p(&Q); }
        _ => panic!("unknown probe"),
    }
}
