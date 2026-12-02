#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

use fxdep_t2p_pm::mkw;
macro_rules! mkw_local { () => { { ::std::fs::write(::std::env::var("MARK").unwrap(), b"x").unwrap(); } } }
fxdep_t2p_pm::make_boom!(t2p_fle_unused_boom);
pub fn t2p_fle_body_e() { fxdep_t2p_pm::mkw!() }
pub fn t2p_fle_body_p() { fxdep_t2p_pm::mkq!() }
pub fn t2p_fle_use_e() { mkw!() }
pub fn t2p_fle_stmt_items_e() { fxdep_t2p_pm::mkw_stmt!(); hidden() }
pub fn t2p_fle_stmt_items_p() { fxdep_t2p_pm::mkq_stmt!(); hidden_q() }
pub fn t2p_fle_macro_rules_ctl() { mkw_local!() }
pub fn t2p_fli_facade_e() { fxdep_t2p_facade::mkw!() }
pub fn t2p_fli_facade_p() { fxdep_t2p_facade::mkq!() }
#[fxdep_t2p_pm::register] pub fn t2p_gen_caller_ctl() { ::std::fs::write(::std::env::var("MARK").unwrap(), b"x").unwrap(); }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_fle_body_e" => { let _ = t2p_fle_body_e(); }
        "t2p_fle_body_p" => { let _ = t2p_fle_body_p(); }
        "t2p_fle_use_e" => { let _ = t2p_fle_use_e(); }
        "t2p_fle_stmt_items_e" => { let _ = t2p_fle_stmt_items_e(); }
        "t2p_fle_stmt_items_p" => { let _ = t2p_fle_stmt_items_p(); }
        "t2p_fle_macro_rules_ctl" => { let _ = t2p_fle_macro_rules_ctl(); }
        "t2p_fli_facade_e" => { let _ = t2p_fli_facade_e(); }
        "t2p_fli_facade_p" => { let _ = t2p_fli_facade_p(); }
        "t2p_gen_caller_ctl" => { let _ = t2p_gen_caller_ctl(); }
        _ => panic!("unknown probe"),
    }
}
