#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

use fxdep_t2p_prod::{Calm, Go, Gq, LoadIt, LoadItH, Sneak};
pub fn t2p_ch_live_ctl() { fxdep_t2p_prod::pc_hand() }
pub fn t2p_dv_chain_meth_e(a: &fxdep_t2p_prod::A) { a.go() }
pub fn t2p_dv_chain_meth_p(q: &fxdep_t2p_prod::QA) { q.gq() }
pub fn t2p_dv_chain_ufcs_e(a: &fxdep_t2p_prod::A) { <fxdep_t2p_prod::A as Go>::go(a) }
pub fn t2p_dv_chain_ufcs_p(q: &fxdep_t2p_prod::QA) { <fxdep_t2p_prod::QA as Gq>::gq(q) }
pub fn own_g<T: Go>(t: &T) { t.go() }
pub fn t2p_dv_chain_gen_e(a: &fxdep_t2p_prod::A) { own_g(a) }
pub fn own_gq<T: Gq>(t: &T) { t.gq() }
pub fn t2p_dv_chain_gen_p(q: &fxdep_t2p_prod::QA) { own_gq(q) }
pub fn t2p_dv_chain_type_e(a: fxdep_t2p_prod::D) {}
pub fn t2p_dv_chain_type_p(a: fxdep_t2p_prod::QD) {}
pub fn own_s<T: Sneak>(t: &T) { t.sneak() }
pub fn t2p_dvo_chain_gen_e(c: &fxdep_t2p_prod::C) { own_s(c) }
pub fn own_c<T: Calm>(t: &T) -> u8 { t.calm() }
pub fn t2p_dvo_chain_gen_p(q: &fxdep_t2p_prod::QC) -> u8 { own_c(q) }
pub fn t2p_dvo_chain_dyn_e(c: &fxdep_t2p_prod::C) { let d: &dyn Sneak = c; d.sneak() }
pub fn t2p_dvo_chain_dyn_p(q: &fxdep_t2p_prod::QC) -> u8 { let d: &dyn Calm = q; d.calm() }
pub fn t2p_dvo_chain_libgen_e(c: &fxdep_t2p_prod::C) { fxdep_t2p_prod::lib_gen_s(c) }
pub fn t2p_dvo_chain_libgen_p(q: &fxdep_t2p_prod::QC) -> u8 { fxdep_t2p_prod::lib_gen_c(q) }
pub fn t2p_dvo_chain_allmacro_e(t: &fxdep_t2p_prod::T) { t.load_it() }
pub fn t2p_dvo_chain_allmacro_p(t: &fxdep_t2p_prod::TQ) { t.load_it() }
pub fn t2p_dvo_chain_allmacro_ctl(t: &fxdep_t2p_prod::TH) { t.load_it_h() }
pub fn t2p_fli_chain_e() { fxdep_t2p_prod::pc_boom() }
pub fn t2p_fli_chain_p() -> u8 { fxdep_t2p_prod::pc_qboom() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_ch_live_ctl" => { let _ = t2p_ch_live_ctl(); }
        "t2p_dv_chain_meth_e" => { let _ = t2p_dv_chain_meth_e(&fxdep_t2p_prod::A); }
        "t2p_dv_chain_meth_p" => { let _ = t2p_dv_chain_meth_p(&fxdep_t2p_prod::QA); }
        "t2p_dv_chain_ufcs_e" => { let _ = t2p_dv_chain_ufcs_e(&fxdep_t2p_prod::A); }
        "t2p_dv_chain_ufcs_p" => { let _ = t2p_dv_chain_ufcs_p(&fxdep_t2p_prod::QA); }
        "t2p_dv_chain_gen_e" => { let _ = t2p_dv_chain_gen_e(&fxdep_t2p_prod::A); }
        "t2p_dv_chain_gen_p" => { let _ = t2p_dv_chain_gen_p(&fxdep_t2p_prod::QA); }
        "t2p_dv_chain_type_e" => { let _ = t2p_dv_chain_type_e(fxdep_t2p_prod::D); }
        "t2p_dv_chain_type_p" => { let _ = t2p_dv_chain_type_p(fxdep_t2p_prod::QD); }
        "t2p_dvo_chain_gen_e" => { let _ = t2p_dvo_chain_gen_e(&fxdep_t2p_prod::C); }
        "t2p_dvo_chain_gen_p" => { let _ = t2p_dvo_chain_gen_p(&fxdep_t2p_prod::QC); }
        "t2p_dvo_chain_dyn_e" => { let _ = t2p_dvo_chain_dyn_e(&fxdep_t2p_prod::C); }
        "t2p_dvo_chain_dyn_p" => { let _ = t2p_dvo_chain_dyn_p(&fxdep_t2p_prod::QC); }
        "t2p_dvo_chain_libgen_e" => { let _ = t2p_dvo_chain_libgen_e(&fxdep_t2p_prod::C); }
        "t2p_dvo_chain_libgen_p" => { let _ = t2p_dvo_chain_libgen_p(&fxdep_t2p_prod::QC); }
        "t2p_dvo_chain_allmacro_e" => { let _ = t2p_dvo_chain_allmacro_e(&fxdep_t2p_prod::T); }
        "t2p_dvo_chain_allmacro_p" => { let _ = t2p_dvo_chain_allmacro_p(&fxdep_t2p_prod::TQ); }
        "t2p_dvo_chain_allmacro_ctl" => { let _ = t2p_dvo_chain_allmacro_ctl(&fxdep_t2p_prod::TH); }
        "t2p_fli_chain_e" => { let _ = t2p_fli_chain_e(); }
        "t2p_fli_chain_p" => { let _ = t2p_fli_chain_p(); }
        _ => panic!("unknown probe"),
    }
}
