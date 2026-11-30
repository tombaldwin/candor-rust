#![allow(dead_code)]
pub fn probe() -> bool { std::env::var("R2143_PROBE").is_ok() }
// a LOUD Drop: reads the environment
pub struct Loud;
impl Drop for Loud { fn drop(&mut self) { if probe() { eprintln!("DROP Loud"); } } }
// a struct that OWNS a Loud through a field (the engine's `owned` closure sees this one)
pub struct Holder { pub l: Loud }
// round 2 — a loud ERROR type: fits inside `std::io::Error` (Box<dyn Error + Send + Sync>) and a `Result<_, LoudErr>`
#[derive(Debug)]
pub struct LoudErr;
impl std::fmt::Display for LoudErr { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("louderr") } }
impl std::error::Error for LoudErr {}
impl Drop for LoudErr { fn drop(&mut self) { if probe() { eprintln!("DROP LoudErr"); } } }
// round 2 — a loud type that is STRUCTURAL-MATCH (derived PartialEq/Eq), so a const of it may be a pattern
#[derive(PartialEq, Eq, Debug)]
pub struct LoudEq(pub u8);
impl Drop for LoudEq { fn drop(&mut self) { if probe() { eprintln!("DROP LoudEq"); } } }
// round 2 — a loud type with a `len()` method (the lane's item-4 dispute: a glob `const v` beating a parameter `v`)
pub struct LoudL;
impl LoudL { pub fn len(&self) -> usize { 7 } }
impl Drop for LoudL { fn drop(&mut self) { if probe() { eprintln!("DROP LoudL"); } } }
// round 2 — a trait for a `Box<dyn Tr>` payload
pub trait Tr { fn t(&self) -> u8 { 0 } }
impl Tr for Loud {}
