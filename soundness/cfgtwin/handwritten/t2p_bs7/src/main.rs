#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

pub fn t2p_inc_body_e() { include!(concat!(env!("OUT_DIR"), "/stmts.rs")); }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_inc_body_e" => { let _ = t2p_inc_body_e(); }
        _ => panic!("unknown probe"),
    }
}
