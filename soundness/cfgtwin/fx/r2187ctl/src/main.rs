#![allow(unused, dead_code, non_camel_case_types)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
use std::any::Any;
trait Tr2187c { fn tag_2187c(&self) -> u8 { 0 } }
struct Quiet2187c; impl Tr2187c for Quiet2187c {}
struct Loud2187c; impl Tr2187c for Loud2187c {} impl Drop for Loud2187c { fn drop(&mut self) { mark!(); } }
fn mk2187c_dyn() -> Box<dyn Tr2187c> { Box::new(Loud2187c) }
pub fn r2187c_dropdyn_ctl(g: Box<dyn Tr2187c>) { drop(g); }
fn mk2187c_any() -> Box<dyn Any> { Box::new(Loud2187c) }
pub fn r2187c_dropany_ctl(g: Box<dyn Any>) { drop(g); }
pub fn r2187c_dropgen_ctl<T: Tr2187c>(g: T) { drop(g); }
pub fn r2187c_dropdynscope_ctl(g: Box<dyn Tr2187c>) { let _g = g; }
pub fn r2187c_dropgenscope_ctl<T: Tr2187c>(g: T) { let _g = g; }
fn mk2187c_impl() -> impl Drop { Loud2187c }
pub fn r2187c_dropimplscope_ctl(g: impl Drop) { let _g = g; }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "r2187c_dropdyn_ctl" => { r2187c_dropdyn_ctl(mk2187c_dyn()); }
        "r2187c_dropany_ctl" => { r2187c_dropany_ctl(mk2187c_any()); }
        "r2187c_dropgen_ctl" => { r2187c_dropgen_ctl(Loud2187c); }
        "r2187c_dropdynscope_ctl" => { r2187c_dropdynscope_ctl(mk2187c_dyn()); }
        "r2187c_dropgenscope_ctl" => { r2187c_dropgenscope_ctl(Loud2187c); }
        "r2187c_dropimplscope_ctl" => { r2187c_dropimplscope_ctl(mk2187c_impl()); }
        _ => panic!(),
    }
}
