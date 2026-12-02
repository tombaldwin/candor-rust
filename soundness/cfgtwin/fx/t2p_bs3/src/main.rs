#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

pub fn t2p_inc_esc_e() { include!("../../outside_t2p_inc_esc.rs"); }
pub fn t2p_inc_esc_p() -> usize { include_str!("/etc/hosts").len() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_inc_esc_e" => { let _ = t2p_inc_esc_e(); }
        "t2p_inc_esc_p" => { let _ = t2p_inc_esc_p(); }
        _ => panic!("unknown probe"),
    }
}
