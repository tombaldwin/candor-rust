#![allow(unused, dead_code, non_camel_case_types)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
struct LoudIt2190(u8);
impl Iterator for LoudIt2190 { type Item = u8; fn next(&mut self) -> Option<u8> { if self.0 == 0 { mark!(); self.0 = 1; Some(1) } else { None } } }
fn mk2190_iter() -> impl Iterator<Item = u8> { LoudIt2190(0) }
pub fn r2190_iterator_e<I: Iterator<Item = u8>>(i: I) { for _ in i {} }
fn mk2190_iterdyn() -> Box<dyn Iterator<Item = u8>> { Box::new(LoudIt2190(0)) }
pub fn r2190_iterdyn_e(i: Box<dyn Iterator<Item = u8>>) { let _: Vec<u8> = i.collect(); }
pub fn r2190_iterhost_e() { for _ in mk2190_iter() {} }
pub fn r2190_iterlet_e() { let it = mk2190_iter(); let _: Vec<u8> = it.collect(); }
pub fn r2190_direct_ctl() { r2190_iterator_e(LoudIt2190(0)); }
struct LoudF2190;
impl std::future::Future for LoudF2190 { type Output = (); fn poll(self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<()> { mark!(); std::task::Poll::Ready(()) } }
fn mk2190_fut() -> impl std::future::Future<Output = ()> { LoudF2190 }
pub fn r2190_future_e<F: std::future::Future<Output = ()>>(f: F) { block_on2190(f); }
pub async fn r2190_await_e<F: std::future::Future<Output = ()>>(f: F) { f.await; }
pub async fn r2190_awaithost_e() { mk2190_fut().await; }

fn block_on2190<F: std::future::Future>(mut f: F) -> F::Output {
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
    fn noop(_: *const ()) {}
    fn clone(p: *const ()) -> RawWaker { RawWaker::new(p, &VT) }
    static VT: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
    let w = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VT)) };
    let mut cx = Context::from_waker(&w);
    let mut f = unsafe { std::pin::Pin::new_unchecked(&mut f) };
    loop { if let Poll::Ready(v) = f.as_mut().poll(&mut cx) { return v; } }
}
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "r2190_iterator_e" => { r2190_iterator_e(mk2190_iter()); }
        "r2190_iterdyn_e" => { r2190_iterdyn_e(mk2190_iterdyn()); }
        "r2190_iterhost_e" => { r2190_iterhost_e(); }
        "r2190_iterlet_e" => { r2190_iterlet_e(); }
        "r2190_direct_ctl" => { r2190_direct_ctl(); }
        "r2190_future_e" => { r2190_future_e(mk2190_fut()); }
        "r2190_await_e" => { block_on2190(r2190_await_e(mk2190_fut())); }
        "r2190_awaithost_e" => { block_on2190(r2190_awaithost_e()); }
        _ => panic!(),
    }
}
