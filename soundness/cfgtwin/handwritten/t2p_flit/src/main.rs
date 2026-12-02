#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

pub struct A; fxdep_t2p_pm::make_drop!(A);
pub struct Q; fxdep_t2p_pm::make_qdrop!(Q);
pub fn t2p_fli_type_e(a: A) {}
pub fn t2p_fli_type_p(q: Q) {}

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_fli_type_e" => { let _ = t2p_fli_type_e(A); }
        "t2p_fli_type_p" => { let _ = t2p_fli_type_p(Q); }
        _ => panic!("unknown probe"),
    }
}
