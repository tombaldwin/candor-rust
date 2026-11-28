#![allow(dead_code, clippy::all)]
pub(crate) mod shared {
    pub struct SharedConn;
    impl SharedConn { pub fn ping(&self) { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } pub fn calm(&self) {} }
}
pub enum ConnType { Shared(shared::SharedConn), None }
pub struct Db { pub inner: ConnType }
impl Db { pub fn connect() -> Db { Db { inner: ConnType::Shared(shared::SharedConn) } } }
