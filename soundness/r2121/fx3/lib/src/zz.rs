pub struct Loud;
impl crate::Sink for Loud { fn put_r2121(&self) -> Option<String> { std::env::var("R2121_PROBE").ok() } }
impl crate::Lone for Loud { fn lone_r2121(&self) -> Option<String> { std::env::var("R2121_PROBE").ok() } }
pub fn free_r2121() -> Option<String> { std::env::var("R2121_PROBE").ok() }
