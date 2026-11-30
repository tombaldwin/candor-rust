pub mod zz;
pub mod kid;
pub fn root_eff() -> bool { std::env::var("R2130_PROBE").is_ok() }
pub fn root_pure() -> bool { false }
