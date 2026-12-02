#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Sneak { fn sneak(&self); }
pub trait Calm { fn calm(&self) -> u8; }

pub struct PS; impl Sneak for PS { fn sneak(&self) {} }
#[derive(Debug)] pub struct C;
pub fn t2p_dvo_closed_s<T: Sneak>(t: &T) { t.sneak() }
pub fn t2p_dvo_closed_ctl(p: &PS) { t2p_dvo_closed_s(p) }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_dvo_closed_s" => { let _ = t2p_dvo_closed_s(&PS); }
        "t2p_dvo_closed_ctl" => { let _ = t2p_dvo_closed_ctl(&PS); }
        _ => panic!("unknown probe"),
    }
}
