#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

#[cfg(has_loud)] pub fn f_arm() { ::std::fs::write(::std::env::var("MARK").unwrap(), b"x").unwrap(); }
#[cfg(not(has_loud))] pub fn f_arm() {}
pub fn t2p_bsc_checkcfg_e() { f_arm() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_bsc_checkcfg_e" => { let _ = t2p_bsc_checkcfg_e(); }
        _ => panic!("unknown probe"),
    }
}
