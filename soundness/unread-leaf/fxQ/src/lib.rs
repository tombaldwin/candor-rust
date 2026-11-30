pub mod kid8;
pub mod o;
include!("inc.rs");
// U7: bare call into the included text, in the including module
pub fn u7_include() -> bool { inc_f() }
pub fn c_q_local() -> bool { q_helper() }
fn q_helper() -> bool { false }
// U7 MIXED: the included call beside a visible effect
pub fn u7_mixed() -> bool { let _ = std::fs::metadata("/"); inc_f() }
