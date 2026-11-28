#![allow(dead_code, clippy::all)]
pub struct Handle;
pub struct Inner;
impl Handle { pub fn inner(&self) -> Option<Inner> { Some(Inner) } }
impl Inner { pub fn queue(&self) { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } pub fn calm(&self) {} }
