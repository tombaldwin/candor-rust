// SOUNDNESS R2139 (Fable's round-2 probe `pn`): globs and calls in NESTED fns. EXECUTED: `R2139_PROBE=executed cargo run --bin run`.
#![allow(dead_code, unused_imports)]
pub mod loudm { pub fn g() -> bool { std::env::var("R2139_PROBE").is_ok() } }
pub mod other { pub fn g() -> bool { false } }
use crate::other::g;
pub fn n1_uncalled() -> bool { fn inner() -> bool { std::env::var("R2139_PROBE").is_ok() } false }
pub fn n2_called() -> bool { fn inner() -> bool { std::env::var("R2139_PROBE").is_ok() } inner() }
pub fn n3_nested_glob_called() -> bool { fn inner() -> bool { use crate::loudm::*; g() } inner() }
pub fn n4_nested_glob_uncalled() -> bool { fn inner() -> bool { use crate::loudm::*; g() } false }
pub fn n5_param_masked(g: fn() -> bool) -> bool { fn inner() -> bool { use crate::loudm::*; g() } let _ = g; inner() }
pub fn n6_outer_glob_nested_call() -> bool { use crate::loudm::*; fn inner() -> bool { g() } inner() }
pub fn c_none() -> bool { g() }
