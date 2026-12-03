#![allow(unused, dead_code, non_camel_case_types)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
use std::any::Any;
trait Tr2187n { fn tag_2187n(&self) -> u8 { 0 } }
struct Quiet2187n; impl Tr2187n for Quiet2187n {}
pub fn r2187n_host_e(fail: bool) { struct Bomb; impl Drop for Bomb { fn drop(&mut self) { mark!(); } } let b = Bomb; if !fail { std::mem::forget(b); } }
pub fn r2187n_dropdyn_q(g: Box<dyn Tr2187n>) { drop(g); }
pub fn r2187n_dropany_q(g: Box<dyn Any>) { drop(g); }
pub fn r2187n_dropgen_q<T>(g: T) { drop(g); }
struct QuietD2187n; impl Drop for QuietD2187n { fn drop(&mut self) { let _ = std::hint::black_box(7u8); } }
pub fn r2187n_dropimpl_q(g: impl Drop) { let _g = g; }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "r2187n_host_e" => { r2187n_host_e(true); }
        "r2187n_dropdyn_q" => { r2187n_dropdyn_q(Box::new(Quiet2187n)); }
        "r2187n_dropany_q" => { r2187n_dropany_q(Box::new(1u8)); }
        "r2187n_dropgen_q" => { r2187n_dropgen_q(1u8); }
        "r2187n_dropimpl_q" => { r2187n_dropimpl_q(QuietD2187n); }
        _ => panic!(),
    }
}
