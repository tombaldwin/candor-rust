#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Go { fn go(&self); }

#[derive(fxdep_t2p_pm::Loud)] #[pm_helper(rename = "x")] pub struct HA;
#[derive(fxdep_t2p_pm::Quiet)] pub struct HAQ;
#[derive(fxdep_t2p_pm::Quiet)] pub struct HF { #[pm_helper] pub x: u8 }
pub fn t2p_helper_inert_p(h: &HA) { h.go() }
pub fn t2p_helper_inert_q(h: &HAQ) { h.go() }
pub fn t2p_helper_field_p(h: &HF) { h.go() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_helper_inert_p" => { let _ = t2p_helper_inert_p(&HA); }
        "t2p_helper_inert_q" => { let _ = t2p_helper_inert_q(&HAQ); }
        "t2p_helper_field_p" => { let _ = t2p_helper_field_p(&HF { x: 0 }); }
        _ => panic!("unknown probe"),
    }
}
