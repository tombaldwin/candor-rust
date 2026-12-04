#![allow(unused, dead_code)]
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
pub static ARMED: AtomicBool = AtomicBool::new(false);
#[macro_export]
macro_rules! mark { () => { if $crate::ARMED.load(std::sync::atomic::Ordering::SeqCst) { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() } }; }
pub trait Tr { fn tag(&self) -> u8 { 0 } }
pub struct Quiet; impl Tr for Quiet {}
pub struct G;
impl Tr for G { fn tag(&self) -> u8 { mark!(); 1 } }
impl Drop for G { fn drop(&mut self) { mark!(); } }
pub fn mk_dyn() -> Box<dyn Tr + Send> { Box::new(G) }
pub fn mk_dyn_blk() -> Box<dyn Tr + Send> { struct L; impl Tr for L {} impl Drop for L { fn drop(&mut self) { mark!(); } } Box::new(L) }
static REG: std::sync::Mutex<Vec<Box<dyn Tr + Send>>> = std::sync::Mutex::new(Vec::new());

// A. stored / forgotten parameters: the destructor does NOT run in this frame
pub fn p_store_dyn(g: Box<dyn Tr + Send>) { REG.lock().unwrap().push(g); }
pub fn p_forget_dyn(g: Box<dyn Tr + Send>) { std::mem::forget(g); }
pub fn p_store_named(g: G) { REG.lock().unwrap().push(Box::new(g)); }
pub fn p_forget_named(g: G) { std::mem::forget(g); }
pub fn p_scope_dyn(g: Box<dyn Tr + Send>) { }
pub fn p_scope_named(g: G) { }
pub fn p_pass_dyn(g: Box<dyn Tr + Send>) { p_scope_dyn(g); }

// B. method dispatch through a LOCAL bound in a generic / dyn / impl body
pub fn q_gen<T: Tr>(g: &T) { g.tag(); }
pub fn q_dyn(g: &dyn Tr) { g.tag(); }
pub fn q_impl(g: &impl Tr) { g.tag(); }

// C. twin-leaf traits: only b::Tw has an effectful implementor
pub mod a { pub trait Tw { fn w(&self) -> u8 { 0 } } pub struct QA; impl Tw for QA {} }
pub mod b { pub trait Tw { fn w(&self) -> u8 { 0 } } pub struct LB; impl Tw for LB { fn w(&self) -> u8 { crate::mark!(); 1 } } impl Drop for LB { fn drop(&mut self) { crate::mark!(); } } }
pub fn t_dyn_a(g: &dyn a::Tw) { g.w(); }
pub fn t_scope_a(g: Box<dyn a::Tw>) { }
pub fn t_dyn_b(g: &dyn b::Tw) { g.w(); }
pub fn t_scope_b(g: Box<dyn b::Tw>) { }

fn main() {
    let p = std::env::args().nth(1).unwrap();
    macro_rules! arm { ($setup:stmt; $call:expr) => {{ $setup; ARMED.store(true, SeqCst); $call; ARMED.store(false, SeqCst); }} }
    match p.as_str() {
        "p_store_dyn" => arm!(let g = mk_dyn_blk(); p_store_dyn(g)),
        "p_forget_dyn" => arm!(let g = mk_dyn_blk(); p_forget_dyn(g)),
        "p_store_named" => arm!(let g = G; p_store_named(g)),
        "p_forget_named" => arm!(let g = G; p_forget_named(g)),
        "p_scope_dyn" => arm!(let g = mk_dyn_blk(); p_scope_dyn(g)),
        "p_scope_named" => arm!(let g = G; p_scope_named(g)),
        "p_pass_dyn" => arm!(let g = mk_dyn_blk(); p_pass_dyn(g)),
        "q_gen" => arm!(let g = G; q_gen(&g)),
        "q_dyn" => arm!(let g = G; q_dyn(&g)),
        "q_impl" => arm!(let g = G; q_impl(&g)),
        "t_dyn_a" => arm!(let g = a::QA; t_dyn_a(&g)),
        "t_scope_a" => arm!(let g: Box<dyn a::Tw> = Box::new(a::QA); t_scope_a(g)),
        "t_dyn_b" => arm!(let g = b::LB; t_dyn_b(&g)),
        "t_scope_b" => arm!(let g: Box<dyn b::Tw> = Box::new(b::LB); t_scope_b(g)),
        _ => panic!("unknown probe"),
    }
    std::mem::forget(REG.lock().unwrap().drain(..).collect::<Vec<_>>());
}
