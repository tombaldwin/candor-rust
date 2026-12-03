#![allow(unused, dead_code, non_camel_case_types)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
use std::any::Any;
trait Tr2187q { fn tag_2187q(&self) -> u8 { 0 } }
fn mk2187q_dyn() -> Box<dyn Tr2187q> { struct G; impl Tr2187q for G {} impl Drop for G { fn drop(&mut self) { let _ = std::hint::black_box(1u8); } } Box::new(G) }
pub fn r2187q_dropdyn_q(g: Box<dyn Tr2187q>) { drop(g); }
pub fn r2187q_dropdynscope_q(g: Box<dyn Tr2187q>) { let _g = g; }
fn mk2187q_any() -> Box<dyn Any> { struct G; impl Drop for G { fn drop(&mut self) { let _ = std::hint::black_box(2u8); } } Box::new(G) }
pub fn r2187q_dropany_q(g: Box<dyn Any>) { drop(g); }
fn mk2187q_gen() -> impl Tr2187q { struct G; impl Tr2187q for G {} impl Drop for G { fn drop(&mut self) { let _ = std::hint::black_box(6u8); } } G }
pub fn r2187q_dropgen_q<T: Tr2187q>(g: T) { drop(g); }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "r2187q_dropdyn_q" => { r2187q_dropdyn_q(mk2187q_dyn()); }
        "r2187q_dropdynscope_q" => { r2187q_dropdynscope_q(mk2187q_dyn()); }
        "r2187q_dropany_q" => { r2187q_dropany_q(mk2187q_any()); }
        "r2187q_dropgen_q" => { r2187q_dropgen_q(mk2187q_gen()); }
        _ => panic!(),
    }
}
