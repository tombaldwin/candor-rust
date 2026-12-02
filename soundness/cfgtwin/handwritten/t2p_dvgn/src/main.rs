#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Go { fn go(&self); }

#[derive(fxdep_t2p_pm::Go)] pub struct A;
pub fn g<T: Go>(t: &T) { t.go() }
pub fn t2p_dv_gen_nopl_e(a: &A) { g(a) }
pub fn t2p_dv_dyn_nopl_e(a: &A) { let d: &dyn Go = a; d.go() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_dv_gen_nopl_e" => { let _ = t2p_dv_gen_nopl_e(&A); }
        "t2p_dv_dyn_nopl_e" => { let _ = t2p_dv_dyn_nopl_e(&A); }
        _ => panic!("unknown probe"),
    }
}
