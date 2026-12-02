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
pub fn t2p_nwc_gen_ctl() { g(&PL) }
pub fn t2p_nwc_drop_serde_ctl(v: SS) { let _ = &v; }
pub fn t2p_nwc_drop_repr_ctl(v: Rp) { let _ = &v; }
pub fn t2p_nwc_drop_te_ctl(v: TE) { let _ = &v; }
pub fn t2p_nwc_drop_pp_ctl(v: PP) { let _ = &v; }
pub fn t2p_nwc_pinned_drop_e(v: PD) { let _ = &v; }
pub fn t2p_nwc_at_e() { poll_once(A.at()) }
pub fn t2p_nwc_inst_e() { inst_w() }
pub fn t2p_nwc_inst_q() -> u8 { inst_n() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_nwc_gen_ctl" => { let _ = t2p_nwc_gen_ctl(); }
        "t2p_nwc_drop_serde_ctl" => { let _ = t2p_nwc_drop_serde_ctl(SS { x: 1 }); }
        "t2p_nwc_drop_repr_ctl" => { let _ = t2p_nwc_drop_repr_ctl(Rp::A); }
        "t2p_nwc_drop_te_ctl" => { let _ = t2p_nwc_drop_te_ctl(TE(1)); }
        "t2p_nwc_drop_pp_ctl" => { let _ = t2p_nwc_drop_pp_ctl(PP { f: 1 }); }
        "t2p_nwc_pinned_drop_e" => { let _ = t2p_nwc_pinned_drop_e(PD { f: 1 }); }
        "t2p_nwc_at_e" => { let _ = t2p_nwc_at_e(); }
        "t2p_nwc_inst_e" => { let _ = t2p_nwc_inst_e(); }
        "t2p_nwc_inst_q" => { let _ = t2p_nwc_inst_q(); }
        _ => panic!("unknown probe"),
    }
}
