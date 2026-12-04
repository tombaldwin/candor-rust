#![allow(unused, dead_code)]
pub static ARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
macro_rules! mark { () => { if crate::ARMED.load(std::sync::atomic::Ordering::SeqCst) { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() } }; }
pub trait Tr { fn tag(&self) -> u8 { 0 } }
pub struct G; impl Tr for G {} impl Drop for G { fn drop(&mut self) { mark!(); } }
pub struct H; impl Drop for H { fn drop(&mut self) { let _ = std::hint::black_box(2u8); } }
pub fn mk_dyn() -> Box<dyn Tr> { Box::new(G) }
pub fn p_two_dyn_drop(g: Box<dyn Tr>) { drop(g); }
pub fn p_two_named_drop(g: G) { drop(g); }
pub fn p_two_named_scope(g: G) { }
pub fn c_two_u32_drop(x: u32) { drop(x); }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    use std::sync::atomic::Ordering::SeqCst;
    match a.as_str() {
        "p_two_dyn_drop" => { let g = mk_dyn(); ARMED.store(true, SeqCst); p_two_dyn_drop(g); ARMED.store(false, SeqCst); }
        "p_two_named_drop" => { ARMED.store(true, SeqCst); p_two_named_drop(G); ARMED.store(false, SeqCst); }
        "p_two_named_scope" => { ARMED.store(true, SeqCst); p_two_named_scope(G); ARMED.store(false, SeqCst); }
        "c_two_u32_drop" => { ARMED.store(true, SeqCst); c_two_u32_drop(1); ARMED.store(false, SeqCst); }
        _ => panic!(),
    }
}
