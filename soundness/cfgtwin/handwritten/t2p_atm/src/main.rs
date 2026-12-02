#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub mod loud {
    pub struct Loud;
    impl Drop for Loud { fn drop(&mut self) { if let Ok(p) = std::env::var("MARK") { std::fs::write(p, "x").unwrap(); } } }
}

#[fxdep_t2p_pm::rewrite_mod] pub mod m { pub fn f() {} }
#[fxdep_t2p_pm::keep_mod] pub mod mq { pub fn fq() {} }
pub mod other { pub fn g() {} pub fn A(l: crate::loud::Loud) -> u8 { std::mem::forget(l); 0 } }
use crate::other::g;
#[fxdep_t2p_pm::add_fn_mod] pub mod mg { pub struct S; }
#[allow(dead_code)] pub mod mg2 { pub struct S2; }
#[fxdep_t2p_pm::add_type_mod] pub mod p8 { pub enum E8 { A(u8), B } }
pub mod p9 { pub enum E9 { A(u8), B } }
// the fxH4 spelling: the enum is reached through a RE-EXPORT (`pub use`), the placement R2143 round 4 withdrew
pub mod pm { #[fxdep_t2p_pm::add_type_mod] pub mod p8r { pub enum E8R { A(u8), B } } pub use self::p8r::E8R; }
pub fn t2p_atm_call_e() { m::f() }
pub fn t2p_atm_call_p() { mq::fq() }
pub fn t2p_atm_glob_e() { use crate::mg::*; g() }
pub fn t2p_atm_glob_ctl() { use crate::mg2::*; g() }
pub fn t2p_atm_type_glob_e(mut v: Vec<crate::loud::Loud>) { use crate::p8::E8::*; let _x = A(v.pop().unwrap()); }
pub fn t2p_atm_type_glob_re_e(mut v: Vec<crate::loud::Loud>) { use crate::pm::E8R::*; let _x = A(v.pop().unwrap()); }
pub fn t2p_atm_type_glob_p(mut v: Vec<u8>) { use crate::p9::E9::*; let _x = A(v.pop().unwrap()); }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_atm_call_e" => { let _ = t2p_atm_call_e(); }
        "t2p_atm_call_p" => { let _ = t2p_atm_call_p(); }
        "t2p_atm_glob_e" => { let _ = t2p_atm_glob_e(); }
        "t2p_atm_glob_ctl" => { let _ = t2p_atm_glob_ctl(); }
        "t2p_atm_type_glob_e" => { let _ = t2p_atm_type_glob_e(vec![loud::Loud]); }
        "t2p_atm_type_glob_re_e" => { let _ = t2p_atm_type_glob_re_e(vec![loud::Loud]); }
        "t2p_atm_type_glob_p" => { let _ = t2p_atm_type_glob_p(vec![1u8]); }
        _ => panic!("unknown probe"),
    }
}
