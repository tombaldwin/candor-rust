// SOUNDNESS R2143 — every position a BODY-level glob supplies a name to, not only call heads (R2139). Ported from Fable's R2139
// merge-review probe (`hp/` + `depmac/`) and extended. EXECUTED: `R2143_PROBE=1 cargo run --bin run` (see `bin/run.rs`).
#[macro_use]
pub mod macros;
pub mod zz;
pub mod other;
pub mod pm;
pub mod k;
pub mod pq;
pub struct X;
