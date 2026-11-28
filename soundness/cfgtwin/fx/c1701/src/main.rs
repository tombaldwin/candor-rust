#![allow(dead_code, unused_imports, clippy::all)]
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop { if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) { return v; } }
}
async fn hold_e(a: fxdep_c1701::Aggregate) { a.await }
async fn hold_q(a: fxdep_c1701::AggregateQ) { a.await }
pub fn r1701_e() { block_on(hold_e(fxdep_c1701::Aggregate)) }
pub fn r1701_q() { block_on(hold_q(fxdep_c1701::AggregateQ)) }
fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "r1701_e" => r1701_e(),
        "r1701_q" => r1701_q(),
        _ => panic!(),
    }
}
