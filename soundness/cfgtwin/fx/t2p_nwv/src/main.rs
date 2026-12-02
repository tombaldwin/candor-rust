#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Go { fn go(&self); }
pub struct PL; impl Go for PL { fn go(&self) {} }
pub fn g<T: Go>(t: &T) { t.go() }
#[async_trait::async_trait] pub trait At { async fn at(&self); }
pub struct A; #[async_trait::async_trait] impl At for A { async fn at(&self) { ::std::fs::write(::std::env::var("MARK").unwrap(), b"x").unwrap(); } }
#[derive(serde::Serialize, serde::Deserialize, Debug)] pub struct SS { pub x: u8 }
#[derive(serde_repr::Serialize_repr, Clone, Copy)] #[repr(u8)] pub enum Rp { A = 1 }
#[derive(thiserror::Error, Debug)] #[error("e {0}")] pub struct TE(pub u8);
#[tracing::instrument] pub fn inst_w() { ::std::fs::write(::std::env::var("MARK").unwrap(), b"x").unwrap(); }
#[tracing::instrument] pub fn inst_n() -> u8 { 3 }
#[pin_project::pin_project] pub struct PP { #[pin] pub f: u8 }
#[pin_project::pin_project(PinnedDrop)] pub struct PD { #[pin] pub f: u8 }
#[pin_project::pinned_drop] impl PinnedDrop for PD { fn drop(self: core::pin::Pin<&mut Self>) { ::std::fs::write(::std::env::var("MARK").unwrap(), b"x").unwrap(); } }
fn poll_once<F: core::future::Future>(f: F) { let w = core::task::Waker::noop(); let mut cx = core::task::Context::from_waker(&w); let mut f = core::pin::pin!(f); let _ = f.as_mut().poll(&mut cx); }
pub trait Shout { fn shout(&self); }
pub struct B;
#[fxdep_t2p_pm::loudify_b(B)] const K: u8 = 1;
pub fn t2p_nwv_meth_e(b: &B) { b.shout() }
pub fn t2p_nwv_gen_ctl() { g(&PL) }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_nwv_meth_e" => { let _ = t2p_nwv_meth_e(&B); }
        "t2p_nwv_gen_ctl" => { let _ = t2p_nwv_gen_ctl(); }
        _ => panic!("unknown probe"),
    }
}
