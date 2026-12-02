#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

#[fxdep_t2p_npm::strip_copy_add_drop] #[derive(Clone, Copy)] pub struct SC;
#[fxdep_t2p_npm::strip_copy_quiet] #[derive(Clone, Copy)] pub struct SQ;
#[derive(fxdep_t2p_npm::Copy)] pub struct DC;
#[derive(fxdep_t2p_npm::Clone)] pub struct DQ;
mod u { use fxdep_t2p_npm::Copy; #[derive(Copy)] pub struct DU; }
#[fxdep_t2p_npm::my_keep] #[derive(Clone, Copy)] pub struct KC;
#[derive(Clone, Copy)] pub struct PC;
pub fn t2p_cpy_strip_e(v: SC) { let _ = &v; }
pub fn t2p_cpy_strip_q(v: SQ) { let _ = &v; }
pub fn t2p_cpy_named_e(v: DC) { let _ = &v; }
pub fn t2p_cpy_named_q(v: DQ) { let _ = &v; }
pub fn t2p_cpy_named_use_e(v: u::DU) { let _ = &v; }
pub fn t2p_cpy_keep_q(v: KC) { let _ = &v; }
pub fn t2p_cpy_plain_ctl(v: PC) { let _ = &v; }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_cpy_strip_e" => { let _ = t2p_cpy_strip_e(SC); }
        "t2p_cpy_strip_q" => { let _ = t2p_cpy_strip_q(SQ); }
        "t2p_cpy_named_e" => { let _ = t2p_cpy_named_e(DC); }
        "t2p_cpy_named_q" => { let _ = t2p_cpy_named_q(DQ); }
        "t2p_cpy_named_use_e" => { let _ = t2p_cpy_named_use_e(u::DU); }
        "t2p_cpy_keep_q" => { let _ = t2p_cpy_keep_q(KC); }
        "t2p_cpy_plain_ctl" => { let _ = t2p_cpy_plain_ctl(PC); }
        _ => panic!("unknown probe"),
    }
}
