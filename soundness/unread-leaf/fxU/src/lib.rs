pub mod zz;
pub mod m;
pub mod rd;
pub mod prelude;
pub mod t9;
pub mod b6;
pub mod t12;
pub mod t13;
pub mod o;
use zz::*;
// U1: module-level glob of the unread module at the root, bare call
pub fn u1_modglob() -> bool { free_g() }
// C1 at the root: an explicit local item shadows the glob
pub fn c1_root_local() -> bool { root_helper() }
fn root_helper() -> bool { false }
// C7 at the root: a bare call the classifier answers through a named import
pub fn c7_root_classified() -> bool { use std::env::var; var("R2130_PROBE").is_ok() }
// U1 MIXED: the same lost call beside an effect the scan DOES see, so the unit HAS a row and a chained consumer JOINS it
pub fn u1_mixed() -> bool { let _ = std::fs::metadata("/"); free_g() }
