#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

#[pm_helper] pub struct HC;
pub fn t2p_helper_ctl() {}

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_helper_ctl" => { let _ = t2p_helper_ctl(); }
        _ => panic!("unknown probe"),
    }
}
