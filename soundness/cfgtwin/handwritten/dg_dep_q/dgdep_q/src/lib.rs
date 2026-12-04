#![allow(unused, dead_code, non_camel_case_types, clippy::all)]
pub static ARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[macro_export]
macro_rules! mark { () => { if $crate::ARMED.load(std::sync::atomic::Ordering::SeqCst) { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() } }; }
pub trait Tr { fn tag(&self) -> u8 { 0 } }
pub struct Quiet; impl Tr for Quiet {}

pub struct G;
impl Tr for G {}
impl Drop for G { fn drop(&mut self) { let _ = std::hint::black_box(1u8); } }
pub fn mk_named() -> G { G }
pub fn mk_impl() -> impl Tr { G }
pub fn mk_dyn() -> Box<dyn Tr> { Box::new(G) }
pub fn mk_dynsend() -> Box<dyn Tr + Send> { Box::new(G) }
pub fn mk_any() -> Box<dyn std::any::Any> { Box::new(G) }
