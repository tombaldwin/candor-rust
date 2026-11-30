fn g() -> bool { std::env::var("R2139_PROBE").is_ok() }
pub fn keep3() -> bool { g() }
