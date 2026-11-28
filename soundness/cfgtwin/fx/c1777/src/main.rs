#![allow(unused)]
// R1778: a global path ::fxdep_c1777 names the extern crate, never the local module of that name
mod fxdep_c1777 { pub fn w() {} pub fn calm() {} }
pub fn r1778_e() { ::fxdep_c1777::w() }
pub fn r1778_q() { ::fxdep_c1777::calm() }
// R1777: a child module's `use fxdep_c1777::w` names the extern crate (the root's `mod fxdep_c1777` is not in its scope)
mod child { use fxdep_c1777::w; pub fn go() { w() } }
mod childq { use fxdep_c1777::calm; pub fn go() { calm() } }
pub fn r1777_e() { child::go() }
pub fn r1777_q() { childq::go() }
fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "r1777_e" => { r1777_e(); }
        "r1777_q" => { r1777_q(); }
        "r1778_e" => { r1778_e(); }
        "r1778_q" => { r1778_q(); }
        _ => panic!("unknown probe"),
    }
}
