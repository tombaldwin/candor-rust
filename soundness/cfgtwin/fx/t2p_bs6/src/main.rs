#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

mod g { include!(concat!(env!("OUT_DIR"), "/gen.rs")); }
pub fn t2p_inc_fn_e() { g::gen_w() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_inc_fn_e" => { let _ = t2p_inc_fn_e(); }
        _ => panic!("unknown probe"),
    }
}
