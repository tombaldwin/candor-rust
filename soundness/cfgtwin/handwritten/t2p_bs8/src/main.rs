#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

mod r { include!("gen_rel.rs"); }
pub fn t2p_inc_rel_e() { r::gen_w() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_inc_rel_e" => { let _ = t2p_inc_rel_e(); }
        _ => panic!("unknown probe"),
    }
}
