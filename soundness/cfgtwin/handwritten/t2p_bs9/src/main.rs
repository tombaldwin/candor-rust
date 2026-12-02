#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

pub fn t2p_inc_body_rel_e() { include!("stmts_rel.rs"); }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_inc_body_rel_e" => { let _ = t2p_inc_body_rel_e(); }
        _ => panic!("unknown probe"),
    }
}
