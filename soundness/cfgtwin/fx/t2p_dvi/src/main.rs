#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Go { fn go(&self); }

impl<T: std::fmt::Debug> Go for T { fn go(&self) {} }
#[derive(Debug, fxdep_t2p_pm::LoudInh)] pub struct A1;   #[derive(Debug, fxdep_t2p_pm::QuietInh)] pub struct Q1;
#[derive(Debug, fxdep_t2p_pm::LoudInh)] pub struct A2;   #[derive(Debug, fxdep_t2p_pm::QuietInh)] pub struct Q2;
pub fn t2p_dvi_meth_e(a: &A1) { a.go() }
pub fn t2p_dvi_meth_p(q: &Q1) { q.go() }
pub fn t2p_dvi_ufcs_e(a: &A2) { A2::go(a) }
pub fn t2p_dvi_ufcs_p(q: &Q2) { Q2::go(q) }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_dvi_meth_e" => { let _ = t2p_dvi_meth_e(&A1); }
        "t2p_dvi_meth_p" => { let _ = t2p_dvi_meth_p(&Q1); }
        "t2p_dvi_ufcs_e" => { let _ = t2p_dvi_ufcs_e(&A2); }
        "t2p_dvi_ufcs_p" => { let _ = t2p_dvi_ufcs_p(&Q2); }
        _ => panic!("unknown probe"),
    }
}
