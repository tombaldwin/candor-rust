// SOUNDNESS R2139 — the module every cell body-globs. Each effectful body reads `R2139_PROBE` and SHADOWS a pure binding of the
// same name outside the glob. `pv` is PRIVATE (a glob does not import it) and `mt` is a MODULE (types namespace only): both are
// controls, and their bodies are effectful so a wrong edge to them would show as a charge.
#![allow(non_snake_case, dead_code)]
pub fn g() -> bool { std::env::var("R2139_PROBE").is_ok() }
pub fn gr() -> bool { std::env::var("R2139_PROBE").is_ok() }
pub fn h() -> bool { std::env::var("R2139_PROBE").is_ok() }
pub fn f() -> bool { std::env::var("R2139_PROBE").is_ok() }
pub fn lc() -> bool { std::env::var("R2139_PROBE").is_ok() }
pub fn drop(_x: u8) -> bool { std::env::var("R2139_PROBE").is_ok() }
pub fn metadata(_p: &str) -> Result<(), ()> { if std::env::var("R2139_PROBE").is_ok() { Ok(()) } else { Err(()) } }
pub(crate) fn gc() -> bool { std::env::var("R2139_PROBE").is_ok() }
fn pv() -> bool { std::env::var("R2139_PROBE").is_ok() }
pub fn pv_use() -> bool { pv() }
pub mod mt {}
pub mod other {
    pub fn og() -> bool { std::env::var("R2139_PROBE").is_ok() }
}
