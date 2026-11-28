#![allow(unused)]
pub trait Go { fn go(&self); }
#[derive(fxdep_fh3pm::Loud)]
pub struct A;
#[derive(fxdep_fh3pm::Quiet)]
pub struct B;
pub fn fh3pm_derive_e() { A.go() }
pub fn fh3pm_derive_q() { B.go() }
#[fxdep_fh3pm::inject]
pub fn fh3pm_attr_e() {}
#[fxdep_fh3pm::keep]
pub fn fh3pm_attr_q() {}
pub fn fh3pm_fnlike_e() { fxdep_fh3pm::mkw!() }
pub fn fh3pm_fnlike_q() { fxdep_fh3pm::mkq!() }
fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "fh3pm_derive_e" => { fh3pm_derive_e(); }
        "fh3pm_derive_q" => { fh3pm_derive_q(); }
        "fh3pm_attr_e" => { fh3pm_attr_e(); }
        "fh3pm_attr_q" => { fh3pm_attr_q(); }
        "fh3pm_fnlike_e" => { fh3pm_fnlike_e(); }
        "fh3pm_fnlike_q" => { fh3pm_fnlike_q(); }
        _ => panic!("unknown probe"),
    }
}
