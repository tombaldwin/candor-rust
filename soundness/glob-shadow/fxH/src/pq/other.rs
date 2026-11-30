#![allow(dead_code, non_snake_case)]
use crate::pq::loud::{Holder, Loud};
// the OUTER bindings `k` imports at module level: every one is PURE (a moved-in value is forgotten, never dropped)
pub fn A(l: Loud) -> u8 { std::mem::forget(l); 0 }
pub fn AB(l: Box<Loud>) -> u8 { std::mem::forget(l); 0 }
pub fn AH(h: Holder) -> u8 { std::mem::forget(h); 0 }
pub fn AN(_x: u32) -> u8 { 0 }
pub fn g8() -> bool { false }
pub fn h() -> bool { false }
pub fn mk() -> Loud { Loud }
