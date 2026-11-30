#![allow(dead_code)]
pub fn probe() -> bool { std::env::var("R2143_PROBE").is_ok() }
// a LOUD Drop: reads the environment
pub struct Loud;
impl Drop for Loud { fn drop(&mut self) { if probe() { eprintln!("DROP Loud"); } } }
// a struct that OWNS a Loud through a field (the engine's `owned` closure sees this one)
pub struct Holder { pub l: Loud }
