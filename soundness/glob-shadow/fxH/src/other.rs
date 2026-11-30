#![allow(dead_code, non_snake_case)]
// the OUTER bindings `k` imports at module level: every one is PURE
pub fn g8() -> bool { false }
pub fn g8c() -> bool { false }
pub fn g12() -> bool { false }
pub fn gu12(_x: u8) -> bool { false }
pub fn g20() -> bool { false }
pub struct S10b;
impl Drop for S10b { fn drop(&mut self) {} }
pub struct D11(pub bool);
impl Default for D11 { fn default() -> D11 { D11(false) } }
pub struct S13 { pub a: u8 }
impl Drop for S13 { fn drop(&mut self) {} }
pub trait Tr14 { fn m14() -> bool { false } }
impl Tr14 for crate::X {}
pub trait Tr16 { fn m16(&self) -> bool { false } }
impl Tr16 for crate::X {}
pub struct S17f;
impl std::fmt::Display for S17f { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str("quiet") } }
pub struct S18;
impl Drop for S18 { fn drop(&mut self) {} }
pub struct U33;
pub fn Io19(_x: u8) -> u8 { 0 }
pub fn Io19d(_x: u8) -> u8 { 0 }
pub trait Tr27 { fn m27() -> bool { false } }
