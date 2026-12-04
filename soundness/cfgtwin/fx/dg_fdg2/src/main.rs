#![allow(unused, dead_code)]
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
pub static ARMED: AtomicBool = AtomicBool::new(false);
#[macro_export]
macro_rules! mark { () => { if $crate::ARMED.load(std::sync::atomic::Ordering::SeqCst) { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() } }; }
pub struct G;
impl Drop for G { fn drop(&mut self) { mark!(); } }
static REG: std::sync::Mutex<Vec<Box<G>>> = std::sync::Mutex::new(Vec::new());
static REGO: std::sync::Mutex<Vec<Option<G>>> = std::sync::Mutex::new(Vec::new());
static REGG: std::sync::Mutex<Vec<G>> = std::sync::Mutex::new(Vec::new());
pub fn s_push_box(g: G) { REG.lock().unwrap().push(Box::new(g)); }
pub fn s_let_box(g: G) { let b = Box::new(g); REG.lock().unwrap().push(b); }
pub fn s_push_some(g: G) { REGO.lock().unwrap().push(Some(g)); }
pub fn s_push_plain(g: G) { REGG.lock().unwrap().push(g); }
pub fn s_ret_box(g: G) -> Box<G> { Box::new(g) }
pub fn s_box_drop(g: G) { let b = Box::new(g); drop(b); }
pub fn s_box_scope(g: G) { let _b = Box::new(g); }
fn main() {
    let p = std::env::args().nth(1).unwrap();
    macro_rules! arm { ($call:expr) => {{ ARMED.store(true, SeqCst); let _r = $call; ARMED.store(false, SeqCst); std::mem::forget(_r); }} }
    match p.as_str() {
        "s_push_box" => arm!(s_push_box(G)),
        "s_let_box" => arm!(s_let_box(G)),
        "s_push_some" => arm!(s_push_some(G)),
        "s_push_plain" => arm!(s_push_plain(G)),
        "s_ret_box" => arm!(s_ret_box(G)),
        "s_box_drop" => arm!(s_box_drop(G)),
        "s_box_scope" => arm!(s_box_scope(G)),
        _ => panic!("unknown probe"),
    }
    std::mem::forget(REG.lock().unwrap().drain(..).collect::<Vec<_>>());
    std::mem::forget(REGO.lock().unwrap().drain(..).collect::<Vec<_>>());
    std::mem::forget(REGG.lock().unwrap().drain(..).collect::<Vec<_>>());
}
