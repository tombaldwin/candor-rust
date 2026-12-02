#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Go { fn go(&self); }

#[derive(fxdep_t2p_pm::Loud)] pub struct A1;   #[derive(fxdep_t2p_pm::Quiet)] pub struct Q1;
#[derive(fxdep_t2p_pm::Loud)] pub struct A2;   #[derive(fxdep_t2p_pm::Quiet)] pub struct Q2;
#[derive(fxdep_t2p_pm::Loud)] pub struct A3;   #[derive(fxdep_t2p_pm::Quiet)] pub struct Q3;
#[derive(fxdep_t2p_pm::LoudDrop)] pub struct D1;  #[derive(fxdep_t2p_pm::QuietDrop)] pub struct DQ1;
#[derive(fxdep_t2p_pm::LoudDrop)] pub struct D2;  #[derive(fxdep_t2p_pm::QuietDrop)] pub struct DQ2;
#[derive(fxdep_t2p_pm::LoudDrop)] pub struct D3;  #[derive(fxdep_t2p_pm::QuietDrop)] pub struct DQ3;
pub fn t2p_dv_meth_e(a: &A1) { a.go() }
pub fn t2p_dv_meth_p(q: &Q1) { q.go() }
pub fn t2p_dv_ufcs_e(a: &A2) { <A2 as Go>::go(a) }
pub fn t2p_dv_ufcs_p(q: &Q2) { <Q2 as Go>::go(q) }
pub fn t2p_dv_path_e(a: &A3) { A3::go(a) }
pub fn t2p_dv_path_p(q: &Q3) { Q3::go(q) }
pub fn t2p_dv_type_e(a: D1) {}
pub fn t2p_dv_type_p(a: DQ1) {}
pub fn t2p_dv_type_let_e() { let _ = D2; }
pub fn t2p_dv_type_let_p() { let _ = DQ2; }
pub fn t2p_dv_type_vec_e(v: Vec<D3>) {}
pub fn t2p_dv_type_vec_p(v: Vec<DQ3>) {}

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_dv_meth_e" => { let _ = t2p_dv_meth_e(&A1); }
        "t2p_dv_meth_p" => { let _ = t2p_dv_meth_p(&Q1); }
        "t2p_dv_ufcs_e" => { let _ = t2p_dv_ufcs_e(&A2); }
        "t2p_dv_ufcs_p" => { let _ = t2p_dv_ufcs_p(&Q2); }
        "t2p_dv_path_e" => { let _ = t2p_dv_path_e(&A3); }
        "t2p_dv_path_p" => { let _ = t2p_dv_path_p(&Q3); }
        "t2p_dv_type_e" => { let _ = t2p_dv_type_e(D1); }
        "t2p_dv_type_p" => { let _ = t2p_dv_type_p(DQ1); }
        "t2p_dv_type_let_e" => { let _ = t2p_dv_type_let_e(); }
        "t2p_dv_type_let_p" => { let _ = t2p_dv_type_let_p(); }
        "t2p_dv_type_vec_e" => { let _ = t2p_dv_type_vec_e(vec![D3]); }
        "t2p_dv_type_vec_p" => { let _ = t2p_dv_type_vec_p(vec![DQ3]); }
        _ => panic!("unknown probe"),
    }
}
