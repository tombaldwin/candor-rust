#![allow(unused, dead_code)]
pub trait Go { fn go(&self); }
impl<T: std::fmt::Debug> Go for T { fn go(&self) {} }
#[derive(Debug, fxdep_t2p_pm::LoudInh)] pub struct A;
#[derive(Debug, fxdep_t2p_pm::QuietInh)] pub struct Q;
