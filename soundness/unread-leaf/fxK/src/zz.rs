pub fn free_k() -> bool { std::env::var("R2130_PROBE").is_ok() }
pub struct Z;
impl crate::Loud3 for Z { fn go(&self) -> bool { std::env::var("R2130_PROBE").is_ok() } }
