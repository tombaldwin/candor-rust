#![allow(unused)]
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};
fn eff() { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); }
fn block<F: Future>(f: F) -> F::Output { let mut f = Box::pin(f); let w = std::task::Waker::noop(); let mut c = Context::from_waker(w); loop { if let Poll::Ready(v) = f.as_mut().poll(&mut c) { return v; } } }
// Fable merge review block 2: LOCAL `trait Socket` + local future `Flush` and a local `Ready`, each sharing a leaf with the dependency's
pub trait Socket { fn flush(&mut self) -> Flush<'_, Self> where Self: Sized { Flush(self) } }
pub struct Flush<'a, S: ?Sized>(&'a mut S);
impl<S: ?Sized> Future for Flush<'_, S> { type Output = (); fn poll(self: Pin<&mut Self>, _c: &mut Context<'_>) -> Poll<()> { eff(); Poll::Ready(()) } }
pub struct Ready;
impl Future for Ready { type Output = (); fn poll(self: Pin<&mut Self>, _c: &mut Context<'_>) -> Poll<()> { eff(); Poll::Ready(()) } }
pub struct Local; impl Socket for Local {}
async fn bound<S: Socket>(s: &mut S) { s.flush().await }
async fn dep_socket(s: &mut fxdep_fh3aw::Socket) { s.flush().await }
async fn dep_ready(r: fxdep_fh3aw::Ready) { r.await }
async fn local_ready(r: Ready) { r.await }
pub fn fh3aw_bound_e() { block(bound(&mut Local)) }
pub fn fh3aw_local_ready_e() { block(local_ready(Ready)) }
pub fn fh3aw_dep_socket_q() { block(dep_socket(&mut fxdep_fh3aw::Socket::new())) }
pub fn fh3aw_dep_ready_q() { block(dep_ready(fxdep_fh3aw::Ready)) }
fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "fh3aw_bound_e" => { fh3aw_bound_e(); }
        "fh3aw_local_ready_e" => { fh3aw_local_ready_e(); }
        "fh3aw_dep_socket_q" => { fh3aw_dep_socket_q(); }
        "fh3aw_dep_ready_q" => { fh3aw_dep_ready_q(); }
        _ => panic!("unknown probe"),
    }
}
