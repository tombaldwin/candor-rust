#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

pub fn t2p_bs_chain_ctl() { fxdep_t2p_bsprod::bs_pure(); fxdep_t2p_pm::mkw!() }
pub fn t2p_bs_chain_pure_ctl() -> u8 { fxdep_t2p_bsprod::bs_pure() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_bs_chain_ctl" => { let _ = t2p_bs_chain_ctl(); }
        "t2p_bs_chain_pure_ctl" => { let _ = t2p_bs_chain_pure_ctl(); }
        _ => panic!("unknown probe"),
    }
}
