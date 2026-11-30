// SOUNDNESS R2139 (Fable's round-2 residuals `pr`): a std glob matched only by a classifier prefix rule (r1), a path-calibrated
// unchained dependency (r2: the witness is `deny(unused_imports)` compiling, i.e. the glob supplies `read`), a crate-local module
// re-exporting an external glob (r3, r3b). EXECUTED: `R2139_PROBE=executed cargo run --offline --bin run` (r1/r3b make symlinks).
#![allow(dead_code, unused_imports)]
pub mod other {
    pub fn g() -> bool { false }
    pub fn symlink(_: &str, _: &str) -> bool { false }
    pub fn read(_: &str) -> bool { false }
}
// R3: a crate-local module that re-exports an EXTERNAL glob
pub mod rex { pub use depl::*; }
pub mod rex2 { pub use std::os::unix::fs::*; }
use crate::other::{g, symlink, read};
// R1: a std module with only a PREFIX classifier rule, and a REAL exported name (`.is_ok()` compiles only against std's io::Result)
#[deny(unused_imports)]
pub fn r1_std_prefix_real() -> bool { use std::os::unix::fs::*; symlink("r2139-r1-target", "r2139-r1-link").is_ok() }
// R2: a PATH-CALIBRATED dependency, unchained; `deny(unused_imports)` makes the glob's supply of `read` a compile-time witness
#[deny(unused_imports)]
pub fn r2_calibrated_unchained() -> bool { use tokio::fs::*; let f = read("x"); std::mem::size_of_val(&f) > 0 }
pub fn r3_local_reexport_ext_glob() -> bool { use crate::rex::*; g() }
#[deny(unused_imports)]
pub fn r3b_local_reexport_std_prefix() -> bool { use crate::rex2::*; symlink("r2139-r3b-target", "r2139-r3b-link").is_ok() }
pub fn c_none() -> bool { g() }
