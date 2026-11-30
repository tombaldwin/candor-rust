// The file the incomplete arm makes unparseable. Every effectful body a cell reaches is here, and each one SHADOWS a pure item
// of the same name outside the body glob that imports it. One local twin per name, so the COMPLETE arm's only extra claimant
// is the one in this file.
pub fn f() -> bool { std::env::var("R2135_PROBE").is_ok() }
pub fn fk() -> bool { std::env::var("R2135_PROBE").is_ok() }
pub fn fb() -> bool { std::env::var("R2135_PROBE").is_ok() }
pub fn g() -> bool { std::env::var("R2135_PROBE").is_ok() }
pub fn h() -> bool { std::env::var("R2135_PROBE").is_ok() }
pub fn metadata(_p: &str) -> Result<(), ()> { if std::env::var("R2135_PROBE").is_ok() { Ok(()) } else { Err(()) } }
