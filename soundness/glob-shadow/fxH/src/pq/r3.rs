#![allow(dead_code, unused_imports)]
// Round 2 (a): a DEPENDENCY macro named `matches`, bound by a NAMED `use` in this module. Its template EVALUATES the tokens after
// the first comma (`let _x = $($p)*`), so `A(..)` there is a value under the glob: an `ErP` that drops its Loud.
use crate::pq::loud::Loud;
use crate::pq::other::A;
use depm::matches;
pub fn a3_dep_matches_named_use(mut v: Vec<Loud>) -> bool { use crate::pq::pm::ErP::*; matches!(v.len(), A(v.pop().unwrap())) }
// control: no glob — `A` is the outer forgetting fn
pub fn c_a3_dep_matches_no_glob(mut v: Vec<Loud>) -> bool { matches!(v.len(), A(v.pop().unwrap())) }
