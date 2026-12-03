#![allow(unused, dead_code, non_camel_case_types)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
fn mk2190d_iter() -> impl Iterator<Item = u8> { struct It(u8); impl Iterator for It { type Item = u8; fn next(&mut self) -> Option<u8> { if self.0 == 0 { mark!(); self.0 = 1; Some(1) } else { None } } } It(0) }
pub fn r2190d_iterator_e<I: Iterator<Item = u8>>(i: I) { for _ in i {} }
pub fn r2190d_iterhost_e() { for _ in mk2190d_iter() {} }
fn mk2190d_iterdyn() -> Box<dyn Iterator<Item = u8>> { struct It(u8); impl Iterator for It { type Item = u8; fn next(&mut self) -> Option<u8> { if self.0 == 0 { mark!(); self.0 = 1; Some(1) } else { None } } } Box::new(It(0)) }
pub fn r2190d_iterdyn_e(i: Box<dyn Iterator<Item = u8>>) { let _: Vec<u8> = i.collect(); }
fn mk2190d_fut() -> impl std::future::Future<Output = ()> {
    struct F; impl std::future::Future for F { type Output = (); fn poll(self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<()> { mark!(); std::task::Poll::Ready(()) } } F
}
pub fn r2190d_future_e<F: std::future::Future<Output = ()>>(f: F) { block_on2190(f); }
pub async fn r2190d_await_e<F: std::future::Future<Output = ()>>(f: F) { f.await; }
fn mk2190d_loc() -> u8 { struct It(u8); impl Iterator for It { type Item = u8; fn next(&mut self) -> Option<u8> { if self.0 == 0 { mark!(); self.0 = 1; Some(1) } else { None } } } It(0).count() as u8 }
pub fn r2190d_localhost_ctl() { let _ = mk2190d_loc(); }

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
        "r2190d_iterator_e" => { r2190d_iterator_e(mk2190d_iter()); }
        "r2190d_iterhost_e" => { r2190d_iterhost_e(); }
        "r2190d_iterdyn_e" => { r2190d_iterdyn_e(mk2190d_iterdyn()); }
        "r2190d_future_e" => { r2190d_future_e(mk2190d_fut()); }
        "r2190d_await_e" => { block_on2190(r2190d_await_e(mk2190d_fut())); }
        "r2190d_localhost_ctl" => { r2190d_localhost_ctl(); }
        _ => panic!(),
    }
}
