// SOUNDNESS R2139 (Fable's round-2 probe `pj`): a glob of a dependency module that lacks `g` (j1, pure) beside one that has it (j2).
#![allow(dead_code, unused_imports)]
pub mod other { pub fn g() -> bool { false } }
use crate::other::g;
// J1: the dependency's `a::b` has NO `g`; its root-level `b` has a loud one. rustc runs the outer pure `g`.
pub fn j1_tail2_miss() -> bool { use depb::a::b::*; g() }
// J2: the dependency's `b` supplies `g` (the positive control)
pub fn j2_exact_hit() -> bool { use depb::b::*; g() }
pub fn c_none() -> bool { g() }
