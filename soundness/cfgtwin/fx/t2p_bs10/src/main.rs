#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

pub fn t2p_inc_str_p() -> &'static str { include_str!(concat!(env!("OUT_DIR"), "/data.txt")) }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_inc_str_p" => { let _ = t2p_inc_str_p(); }
        _ => panic!("unknown probe"),
    }
}
