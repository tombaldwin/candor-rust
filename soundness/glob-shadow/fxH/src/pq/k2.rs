#![allow(dead_code, non_snake_case, unused_imports, unused_variables, non_upper_case_globals, unreachable_patterns)]
// Round-2 cells. Outer bindings: module-level named `use`s of `other`'s PURE fns; a body glob of a re-exported enum supplies a
// same-named variant CONSTRUCTOR. Executed ground truth: `R2143_PROBE=1 cargo run --bin run` prints `DROP <type>` for a cell that drops.
use crate::pq::loud::{Loud, LoudEq, LoudErr, LoudL, Tr};
use crate::pq::other::{A, AG, AR, AR2, AS, AT};
use crate::pq::pm::sh::Box;
use std::io::{Error, ErrorKind};

// ---------- (a) the `matches!` PATTERN skip ----------
// A1 — the scrutinee is a CLOSURE: the first top-level comma is inside its parameter list, so the lane's "expression" is `|_a: u8`
// and `b: Loud| A(b), f` is skipped as the pattern. The guard CALLS the closure, which constructs `ErP::A(..)` under the glob and
// drops it (DROP Loud).
pub fn a1_matches_closure_params(mut v: Vec<Loud>) -> bool {
    use crate::pq::pm::ErP::*;
    matches!(|_a: u8, b: Loud| A(b), f if { let _r = f(0, v.pop().unwrap()); false })
}
// control: the same without the glob — `A` is the outer forgetting fn
pub fn c_a1_closure_params_no_glob(mut v: Vec<Loud>) -> bool {
    matches!(|_a: u8, b: Loud| A(b), f if { let _r = f(0, v.pop().unwrap()); false })
}
// A2 — a const of a DROP type (structural-match) as the pattern, under a MODULE glob; the scrutinee is a field of `self` so no
// expression-side name can be hedged. Does matching against the const construct or drop a `LoudEq`?
pub struct W { pub k: LoudEq }
impl W {
    pub fn a2_const_pattern_drop_type(&self) -> bool { use crate::pq::cst::*; matches!(self.k, LQ) }
    // A2b — the same const pattern inside a `match` (no macro): the engine's pattern walk is not gated by `matches!`
    pub fn a2b_const_pattern_plain_match(&self) -> bool { use crate::pq::cst::*; match self.k { LQ => true, _ => false } }
}
// A6 — std-pinned `matches!` with the pattern naming a variant and the SCRUTINEE constructing a variant value (expression side
// is read): the lane must still hedge
pub fn a6_matches_scrutinee_value(mut v: Vec<Loud>) -> bool {
    use crate::pq::pm::ErP::*;
    matches!(A(v.pop().unwrap()), B)
}

// ---------- (b) `payload_drop_free`'s std-container list ----------
// B1 — re-exported enum whose payload is spelled `Result<u8>` where `Result` is `std::io::Result` (a std ALIAS imported by name
// into the enum's module). The value constructed owns a `LoudErr` through `io::Error`'s boxed custom error.
pub fn b1_reexport_io_result_payload(mut v: Vec<LoudErr>) -> bool {
    use crate::pq::pm::ErR::*;
    let _x = AR(Err(Error::new(ErrorKind::Other, v.pop().unwrap())));
    false
}
pub fn c_b1_io_result_no_glob(mut v: Vec<LoudErr>) -> bool { let _x = AR(Err(Error::new(ErrorKind::Other, v.pop().unwrap()))); false }
// B2 — the crate's OWN `type Result<T> = Result<T, LoudErr>` alias, imported by name into the enum's module
pub fn b2_reexport_local_alias_result(mut v: Vec<LoudErr>) -> bool { use crate::pq::pm::ErR2::*; let _x = AR2(Err(v.pop().unwrap())); false }
pub fn c_b2_local_alias_no_glob(mut v: Vec<LoudErr>) -> bool { let _x = AR2(Err(v.pop().unwrap())); false }
// B4 — `Box<dyn Tr>` payload
pub fn b4_reexport_dyn_payload(mut v: Vec<Loud>) -> bool { use crate::pq::pm::ErT::*; let _x = AT(std::boxed::Box::new(v.pop().unwrap())); false }
// B6 — generic payload `AG(T)`
pub fn b6_reexport_generic_payload(mut v: Vec<Loud>) -> bool { use crate::pq::pm::ErG::*; let _x = AG(v.pop().unwrap()); false }
// B7 — payload spelled `Box`, a crate-local struct that shadows std's name
pub fn b7_reexport_shadowed_box(mut v: Vec<Loud>) -> bool { use crate::pq::pm::ErS::*; let _x = AS(Box(v.pop().unwrap())); false }
pub fn c_b7_shadowed_box_no_glob(mut v: Vec<Loud>) -> bool { let _x = AS(Box(v.pop().unwrap())); false }

// ---------- (d) the lane's item-4 dispute ----------
// D1 — a glob `const v: LoudL` versus the fn PARAMETER `v: Vec<u8>`: whichever `v.len()` reads decides the result (7 > 0 vs 0 > 0)
// and the const's temporary drops (DROP LoudL)
pub fn d1_param_vs_glob_const(v: Vec<u8>) -> bool { use crate::pq::cst::*; v.len() > 0 }
pub fn c_d1_param_no_glob(v: Vec<u8>) -> bool { v.len() > 0 }
// D2 — a match-arm identifier `x` versus a glob `const x: u8 = 3`: `Some(x)` is a CONST pattern if the glob wins (Some(5) then
// falls to `_`)
pub fn d2_pattern_ident_vs_glob_const(o: Option<u8>) -> bool { use crate::pq::cst::*; match o { Some(x) => true, _ => false } }
pub fn c_d2_pattern_ident_no_glob(o: Option<u8>) -> bool { match o { Some(x) => true, _ => false } }
