#![allow(unused, dead_code, non_camel_case_types, clippy::all)]
use dgdep_l::{Tr, Quiet, G, ARMED};

pub fn q_gen_scope<T: Tr>(g: T) {}
pub fn q_gen_drop<T: Tr>(g: T) { drop(g); }
pub fn q_ugen_scope<T>(g: T) {}
pub fn q_impl_scope(g: impl Tr) {}
pub fn q_dyn_scope(g: Box<dyn Tr>) {}
pub fn q_any_scope(g: Box<dyn std::any::Any>) {}
pub fn w_gen_scope() { q_gen_scope(G) }
pub fn w_gen_drop() { q_gen_drop(G) }
pub fn w_ugen_scope() { q_ugen_scope(G) }
pub fn w_impl_scope() { q_impl_scope(G) }
pub fn w_dyn_scope() { q_dyn_scope(Box::new(G)) }
pub fn w_any_scope() { q_any_scope(Box::new(G)) }
pub fn w_gen_fwd(g: G) { q_gen_scope(g) }
pub fn w_dyn_fwd(g: G) { q_dyn_scope(Box::new(g)) }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "w_gen_scope" => { ARMED.store(true, std::sync::atomic::Ordering::SeqCst); w_gen_scope(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); }
        "w_gen_drop" => { ARMED.store(true, std::sync::atomic::Ordering::SeqCst); w_gen_drop(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); }
        "w_ugen_scope" => { ARMED.store(true, std::sync::atomic::Ordering::SeqCst); w_ugen_scope(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); }
        "w_impl_scope" => { ARMED.store(true, std::sync::atomic::Ordering::SeqCst); w_impl_scope(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); }
        "w_dyn_scope" => { ARMED.store(true, std::sync::atomic::Ordering::SeqCst); w_dyn_scope(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); }
        "w_any_scope" => { ARMED.store(true, std::sync::atomic::Ordering::SeqCst); w_any_scope(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); }
        "w_gen_fwd" => { ARMED.store(true, std::sync::atomic::Ordering::SeqCst); w_gen_fwd(G); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); }
        "w_dyn_fwd" => { ARMED.store(true, std::sync::atomic::Ordering::SeqCst); w_dyn_fwd(G); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); }
        _ => panic!("unknown probe"),
    }
}
