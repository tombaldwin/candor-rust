#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

fxdep_t2p_pm::make_boom!(t2p_boom);
fxdep_t2p_pm::make_qboom!(t2p_qboom);
pub fn t2p_fli_call_e() { t2p_boom() }
pub fn t2p_fli_call_p() -> u8 { t2p_qboom() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_fli_call_e" => { let _ = t2p_fli_call_e(); }
        "t2p_fli_call_p" => { let _ = t2p_fli_call_p(); }
        _ => panic!("unknown probe"),
    }
}
