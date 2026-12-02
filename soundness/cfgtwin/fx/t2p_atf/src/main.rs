#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Go { fn go(&self); }

#[fxdep_t2p_pm::inject] pub fn t2p_atf_f() {}
#[fxdep_t2p_pm::keep] pub fn t2p_atf_g() {}
#[rustfmt::skip] #[clippy::cognitive_complexity = "9"] pub fn t2p_atf_tool_p() {}
#[diagnostic::on_unimplemented(message = "x")] pub trait ToolT {}
#[inline] #[must_use] #[track_caller] #[cold] pub fn t2p_atf_builtin_p() -> u8 { 1 }
pub struct A1; pub struct Q1; pub struct A2; pub struct Q2;
#[fxdep_t2p_pm::loud_impl] impl Go for A1 { fn go(&self) {} }
#[fxdep_t2p_pm::keep_impl] impl Go for Q1 { fn go(&self) {} }
#[fxdep_t2p_pm::loud_trait] pub trait Tr { }
impl Tr for A2 {}
#[fxdep_t2p_pm::keep_trait] pub trait Tr2 { fn go2(&self) {} }
impl Tr2 for Q2 {}
pub fn t2p_atf_call_e() { t2p_atf_f() }
pub fn t2p_atf_call_p() { t2p_atf_g() }
pub fn t2p_ati_meth_e(a: &A1) { a.go() }
pub fn t2p_ati_meth_p(q: &Q1) { q.go() }
pub fn t2p_atT_meth_e(a: &A2) { a.go() }
pub fn t2p_atT_meth_p(q: &Q2) { q.go2() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_atf_call_e" => { let _ = t2p_atf_call_e(); }
        "t2p_atf_call_p" => { let _ = t2p_atf_call_p(); }
        "t2p_atf_tool_p" => { let _ = t2p_atf_tool_p(); }
        "t2p_atf_builtin_p" => { let _ = t2p_atf_builtin_p(); }
        "t2p_ati_meth_e" => { let _ = t2p_ati_meth_e(&A1); }
        "t2p_ati_meth_p" => { let _ = t2p_ati_meth_p(&Q1); }
        "t2p_atT_meth_e" => { let _ = t2p_atT_meth_e(&A2); }
        "t2p_atT_meth_p" => { let _ = t2p_atT_meth_p(&Q2); }
        _ => panic!("unknown probe"),
    }
}
