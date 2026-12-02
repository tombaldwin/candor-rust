#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub mod loud {
    pub struct Loud;
    impl Drop for Loud { fn drop(&mut self) { if let Ok(p) = std::env::var("MARK") { std::fs::write(p, "x").unwrap(); } } }
}

pub mod other { pub fn g() {} }
use crate::other::g;
pub mod m { #[derive(fxdep_t2p_pm::AddFn)] pub struct S; }
pub mod m2 { #[derive(Debug)] pub struct S2; }
pub mod p8d { #[derive(fxdep_t2p_pm::AliasU8)] pub struct S8; pub enum E8 { A(u8), B } }
pub mod pmd { pub mod p8r { #[derive(fxdep_t2p_pm::AliasU8)] pub struct S8R; pub enum E8R { A(u8), B } } pub use self::p8r::E8R; }
pub mod p9d { #[derive(fxdep_t2p_pm::AliasNone)] pub struct S9; pub enum E9 { A(u8), B } }
pub fn t2p_dv_glob_e() { use crate::m::*; g() }
pub fn t2p_dv_glob_ctl() { use crate::m2::*; g() }
pub fn t2p_dvt_glob_e(mut v: Vec<crate::loud::Loud>) { use crate::p8d::E8::*; let _x = A(v.pop().unwrap()); }
pub fn t2p_dvt_glob_re_e(mut v: Vec<crate::loud::Loud>) { use crate::pmd::E8R::*; let _x = A(v.pop().unwrap()); }
pub fn t2p_dvt_glob_p(mut v: Vec<u8>) { use crate::p9d::E9::*; let _x = A(v.pop().unwrap()); }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_dv_glob_e" => { let _ = t2p_dv_glob_e(); }
        "t2p_dv_glob_ctl" => { let _ = t2p_dv_glob_ctl(); }
        "t2p_dvt_glob_e" => { let _ = t2p_dvt_glob_e(vec![loud::Loud]); }
        "t2p_dvt_glob_re_e" => { let _ = t2p_dvt_glob_re_e(vec![loud::Loud]); }
        "t2p_dvt_glob_p" => { let _ = t2p_dvt_glob_p(vec![1u8]); }
        _ => panic!("unknown probe"),
    }
}
