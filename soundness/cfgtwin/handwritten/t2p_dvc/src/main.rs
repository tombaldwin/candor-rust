#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Go { fn go(&self); }
pub trait Shout { fn shout(&self); }
pub trait Mute { fn mute(&self) -> u8; }

#[cfg_attr(not(feature = "off"), derive(fxdep_t2p_pm::Loud))] pub struct CA;
#[cfg_attr(not(feature = "off"), derive(fxdep_t2p_pm::Quiet))] pub struct CQ;
#[cfg_attr(not(feature = "off"), fxdep_t2p_pm::loudify)] pub struct CB;
#[cfg_attr(not(feature = "off"), fxdep_t2p_pm::hushify)] pub struct CBQ;
#[cfg_attr(feature = "off", derive(fxdep_t2p_pm::Loud))] pub struct OA;
impl Go for OA { fn go(&self) {} }
#[cfg_attr(not(feature = "off"), fxdep_t2p_pm::inject)] pub fn t2p_atc_fn_f() {}
#[cfg_attr(not(feature = "off"), fxdep_t2p_pm::keep)] pub fn t2p_atc_fn_g() {}
pub fn t2p_dvc_meth_e(a: &CA) { a.go() }
pub fn t2p_dvc_meth_p(q: &CQ) { q.go() }
pub fn t2p_dvc_attr_e(b: &CB) { b.shout() }
pub fn t2p_dvc_attr_p(q: &CBQ) -> u8 { q.mute() }
pub fn t2p_dvc_off_p(o: &OA) { o.go() }
pub fn t2p_atc_fn_e() { t2p_atc_fn_f() }
pub fn t2p_atc_fn_p() { t2p_atc_fn_g() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_dvc_meth_e" => { let _ = t2p_dvc_meth_e(&CA); }
        "t2p_dvc_meth_p" => { let _ = t2p_dvc_meth_p(&CQ); }
        "t2p_dvc_attr_e" => { let _ = t2p_dvc_attr_e(&CB); }
        "t2p_dvc_attr_p" => { let _ = t2p_dvc_attr_p(&CBQ); }
        "t2p_dvc_off_p" => { let _ = t2p_dvc_off_p(&OA); }
        "t2p_atc_fn_e" => { let _ = t2p_atc_fn_e(); }
        "t2p_atc_fn_p" => { let _ = t2p_atc_fn_p(); }
        _ => panic!("unknown probe"),
    }
}
