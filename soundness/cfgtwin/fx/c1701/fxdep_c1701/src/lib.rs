#![allow(dead_code, clippy::all)]
pub struct Aggregate;
pub struct AggregateQ;
impl std::future::IntoFuture for Aggregate {
    type Output = (); type IntoFuture = std::future::Ready<()>;
    fn into_future(self) -> Self::IntoFuture { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); std::future::ready(()) }
}
impl std::future::IntoFuture for AggregateQ {
    type Output = (); type IntoFuture = std::future::Ready<()>;
    fn into_future(self) -> Self::IntoFuture { std::future::ready(()) }
}
