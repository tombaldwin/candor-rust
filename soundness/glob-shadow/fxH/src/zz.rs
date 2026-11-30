#![allow(non_snake_case, dead_code, non_camel_case_types)]
// the GLOB's module: every same-named item reads the environment (loud)
fn probe() -> bool { std::env::var("R2143_PROBE").is_ok() }
pub fn g8() -> bool { probe() }
pub fn g8c() -> bool { probe() }
pub fn g12() -> bool { probe() }
pub fn gu12(_x: u8) -> bool { probe() }
pub struct S10b;
impl Drop for S10b { fn drop(&mut self) { if probe() { eprintln!("DROP zz::S10b"); } } }
pub struct D11(pub bool);
impl Default for D11 { fn default() -> D11 { D11(probe()) } }
pub struct S13 { pub a: u8 }
impl Drop for S13 { fn drop(&mut self) { if probe() { eprintln!("DROP zz::S13"); } } }
pub trait Tr14 { fn m14() -> bool { probe() } }
impl Tr14 for crate::X {}
pub trait Tr16 { fn m16(&self) -> bool { probe() } }
impl Tr16 for crate::X {}
pub struct S17f;
impl std::fmt::Display for S17f { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str(if probe() { "LOUD" } else { "quiet" }) } }
pub trait Tr27 { fn m27() -> bool { probe() } }
// an ENUM with a loud Drop: a glob of it supplies the unit variant `S18`, whose value drops an `E18`
pub enum E18 { S18 }
impl Drop for E18 { fn drop(&mut self) { if probe() { eprintln!("DROP zz::E18"); } } }
// an ENUM with no Drop: its glob supplies only constructors, which run nothing
pub enum E33 { U33, W33(u8) }
macro_rules! zmac24 { () => { crate::zz::g8() }; }
pub(crate) use zmac24 as mac24;
