pub mod b { pub fn g() -> bool { std::env::var("R2139_PROBE").is_ok() } }
pub mod a { pub mod b { pub fn h() -> bool { false } } }
