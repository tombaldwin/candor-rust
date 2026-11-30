use crate::zz::*;
use crate::rd::*;
// U2: sibling module globs the unread module
pub fn u2_sibling_glob() -> bool { free_s() }
// C1: a local fn shadows the glob
pub fn c1_glob_shadowed() -> bool { local_s() }
fn local_s() -> bool { false }
// C2: prelude bare calls
pub fn c2_glob_prelude(v: Vec<u8>) -> usize { drop(v); size_of::<u8>() }
// C3: qualified std call
pub fn c3_glob_std_path() -> bool { std::env::var("R2130_PROBE").is_ok() }
// C4: a glob of a READ module beside the unread one resolves to a unit
pub fn c4_read_glob() -> bool { rd_f() }
// C7: classifier-answered bare call via a named import
pub fn c7_classified() -> bool { use std::env::var; var("R2130_PROBE").is_ok() }
// a let-bound closure is not a call into a module
pub fn c8_closure() -> bool { let k = || false; k() }
