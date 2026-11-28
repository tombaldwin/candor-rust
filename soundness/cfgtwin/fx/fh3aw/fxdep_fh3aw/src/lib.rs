use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};
pub struct Socket;
pub struct Ready;
impl Future for Ready { type Output = (); fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> { Poll::Ready(()) } }
impl Socket { pub fn new() -> Socket { Socket } pub fn flush(&mut self) -> Ready { Ready } }
