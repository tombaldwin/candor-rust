#![allow(dead_code, non_snake_case)]
use crate::pq::loud::{Holder, Loud, Tr};
// the OUTER bindings `k`/`k2` import at module level: every one is PURE (a moved-in value is forgotten, never dropped)
pub fn A(l: Loud) -> u8 { std::mem::forget(l); 0 }
pub fn AB(l: Box<Loud>) -> u8 { std::mem::forget(l); 0 }
pub fn AH(h: Holder) -> u8 { std::mem::forget(h); 0 }
pub fn AN(_x: u32) -> u8 { 0 }
pub fn g8() -> bool { false }
pub fn h() -> bool { false }
pub fn mk() -> Loud { Loud }
// round 2 outer twins
pub fn AR(r: std::io::Result<u8>) -> u8 { std::mem::forget(r); 0 }
pub fn AR2(r: crate::pq::alias::Result<u8>) -> u8 { std::mem::forget(r); 0 }
pub fn AT(b: Box<dyn Tr>) -> u8 { std::mem::forget(b); 0 }
pub fn AG<T>(t: T) -> u8 { std::mem::forget(t); 0 }
pub fn AS(b: crate::pq::pm::sh::Box) -> u8 { std::mem::forget(b); 0 }
