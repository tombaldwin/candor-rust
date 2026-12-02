#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

use fxdep_t2p_prodi::Go;
pub fn t2p_dvi_chain_e(a: &fxdep_t2p_prodi::A) { a.go() }
pub fn t2p_dvi_chain_p(q: &fxdep_t2p_prodi::Q) { q.go() }
pub fn t2p_dvi_chain_ctl() {}

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_dvi_chain_e" => { let _ = t2p_dvi_chain_e(&fxdep_t2p_prodi::A); }
        "t2p_dvi_chain_p" => { let _ = t2p_dvi_chain_p(&fxdep_t2p_prodi::Q); }
        _ => panic!("unknown probe"),
    }
}
