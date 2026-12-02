#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

pub trait LoadIt { fn load_it(&self); }
pub struct A; fxdep_t2p_pm::make_impl!(A);
pub struct Q; fxdep_t2p_pm::make_qimpl!(Q);
pub fn t2p_fli_impl_e(a: &A) { a.load_it() }
pub fn t2p_fli_impl_p(q: &Q) { q.load_it() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_fli_impl_e" => { let _ = t2p_fli_impl_e(&A); }
        "t2p_fli_impl_p" => { let _ = t2p_fli_impl_p(&Q); }
        _ => panic!("unknown probe"),
    }
}
