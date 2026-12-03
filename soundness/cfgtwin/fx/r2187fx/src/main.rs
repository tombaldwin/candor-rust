#![allow(unused, dead_code, non_camel_case_types)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
use std::any::Any;
use std::mem::ManuallyDrop;
trait Tr2187h { fn tag_2187h(&self) -> u8 { 0 } }
struct Quiet2187h; impl Tr2187h for Quiet2187h {}
fn mk2187_dyn() -> Box<dyn Tr2187h> { struct G; impl Tr2187h for G {} impl Drop for G { fn drop(&mut self) { mark!(); } } Box::new(G) }
pub fn r2187_dropdyn_e(g: Box<dyn Tr2187h>) { drop(g); }
pub fn r2187_dropdynscope_e(g: Box<dyn Tr2187h>) { let _g = g; }
fn mk2187_any() -> Box<dyn Any> { struct G; impl Drop for G { fn drop(&mut self) { mark!(); } } Box::new(G) }
pub fn r2187_dropany_e(g: Box<dyn Any>) { drop(g); }
trait Tr2187g { fn tag_2187g(&self) -> u8 { 0 } }
struct Quiet2187g; impl Tr2187g for Quiet2187g {}
fn mk2187_gen() -> impl Tr2187g { struct G; impl Tr2187g for G {} impl Drop for G { fn drop(&mut self) { mark!(); } } G }
pub fn r2187_dropgen_e<T: Tr2187g>(g: T) { drop(g); }
pub fn r2187_dropgenscope_e<T: Tr2187g>(g: T) { let _g = g; }
struct Holder2187 { g: Option<Box<dyn Any>> }
fn fill2187(h: &mut Holder2187) { struct G; impl Drop for G { fn drop(&mut self) { mark!(); } } h.g = Some(Box::new(G)); }
pub fn r2187_dropfield_e(h: Holder2187) { drop(h); }
fn mk2187_impl() -> impl Drop { struct G; impl Drop for G { fn drop(&mut self) { mark!(); } } G }
pub fn r2187_dropimpl_e(g: impl Drop) { drop(g); }
pub fn r2187_dropimplscope_e(g: impl Drop) { let _g = g; }
fn defer2187<F: FnOnce() -> R, R>(f: F) -> impl Drop {
    struct Defer<F: FnOnce() -> R, R>(ManuallyDrop<F>);
    impl<F: FnOnce() -> R, R> Drop for Defer<F, R> { fn drop(&mut self) { unsafe { ManuallyDrop::take(&mut self.0)(); } } }
    Defer(ManuallyDrop::new(f))
}
fn mk2187_defer() -> impl Drop { defer2187(|| mark!()) }
pub fn r2187_deferdrop_e(g: impl Drop) { drop(g); }
pub fn r2187_dropcaller_ctl() { let _g = mk2187_impl(); }
pub fn r2187_deferhost_ctl() { let _g = defer2187(|| mark!()); }
pub fn r2187_deferpass_ctl() { let g = mk2187_defer(); r2187_deferdrop_e(g); }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "r2187_dropdyn_e" => { r2187_dropdyn_e(mk2187_dyn()); }
        "r2187_dropdynscope_e" => { r2187_dropdynscope_e(mk2187_dyn()); }
        "r2187_dropany_e" => { r2187_dropany_e(mk2187_any()); }
        "r2187_dropgen_e" => { r2187_dropgen_e(mk2187_gen()); }
        "r2187_dropgenscope_e" => { r2187_dropgenscope_e(mk2187_gen()); }
        "r2187_dropfield_e" => { let mut h = Holder2187 { g: None }; fill2187(&mut h); r2187_dropfield_e(h); }
        "r2187_dropimpl_e" => { r2187_dropimpl_e(mk2187_impl()); }
        "r2187_dropimplscope_e" => { r2187_dropimplscope_e(mk2187_impl()); }
        "r2187_deferdrop_e" => { r2187_deferdrop_e(mk2187_defer()); }
        "r2187_dropcaller_ctl" => { r2187_dropcaller_ctl(); }
        "r2187_deferhost_ctl" => { r2187_deferhost_ctl(); }
        "r2187_deferpass_ctl" => { r2187_deferpass_ctl(); }
        _ => panic!(),
    }
}
