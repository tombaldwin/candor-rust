#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Shout { fn shout(&self); }
pub struct PB; impl Shout for PB { fn shout(&self) {} }

mod a { use fxdep_t2p_npm::my_attr; #[derive(Debug)] #[my_attr] pub struct S1; }
mod aq { use fxdep_t2p_npm::my_keep; #[derive(Debug)] #[my_keep] pub struct Q1; }
mod gl { use fxdep_t2p_npm::*; #[derive(Debug)] #[my_attr] pub struct S2; #[derive(Debug)] #[my_keep] pub struct Q2; }
mod sh { use fxdep_t2p_npm::my_shout; #[derive(Debug)] #[my_shout] pub struct S4; }
mod shq { use fxdep_t2p_npm::my_hush; #[derive(Debug)] #[my_hush] pub struct Q4; }
mod hd { use fxdep_t2p_npm::*; #[derive(Helped)] #[helped] #[my_attr] pub struct S5; #[derive(Helped)] #[helped] pub struct Q5; }
pub fn t2p_r2160_use_e(v: a::S1) { let _ = &v; }
pub fn t2p_r2160_use_q(v: aq::Q1) { let _ = &v; }
pub fn t2p_r2160_glob_e(v: gl::S2) { let _ = &v; }
pub fn t2p_r2160_glob_q(v: gl::Q2) { let _ = &v; }
pub fn t2p_r2160_meth_e(s: &sh::S4) { s.shout() }
pub fn t2p_r2160_meth_q(q: &shq::Q4) { q.shout() }
pub fn t2p_r2160_helped_e(v: hd::S5) { let _ = &v; }
pub fn t2p_r2160_helped_q(v: hd::Q5) { let _ = &v; }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_r2160_use_e" => { let _ = t2p_r2160_use_e(a::S1); }
        "t2p_r2160_use_q" => { let _ = t2p_r2160_use_q(aq::Q1); }
        "t2p_r2160_glob_e" => { let _ = t2p_r2160_glob_e(gl::S2); }
        "t2p_r2160_glob_q" => { let _ = t2p_r2160_glob_q(gl::Q2); }
        "t2p_r2160_meth_e" => { let _ = t2p_r2160_meth_e(&sh::S4); }
        "t2p_r2160_meth_q" => { let _ = t2p_r2160_meth_q(&shq::Q4); }
        "t2p_r2160_helped_e" => { let _ = t2p_r2160_helped_e(hd::S5); }
        "t2p_r2160_helped_q" => { let _ = t2p_r2160_helped_q(hd::Q5); }
        _ => panic!("unknown probe"),
    }
}
