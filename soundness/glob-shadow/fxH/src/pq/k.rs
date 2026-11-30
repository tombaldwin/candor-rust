#![allow(dead_code, non_snake_case, unused_imports, unused_variables)]
// Outer bindings: module-level named `use`s of `other`'s PURE fns. Each body glob of a RE-EXPORTED enum supplies a same-named
// variant CONSTRUCTOR whose payload owns a loud Drop; rustc resolves `A(..)` into the glob and drops the enum at scope end.
use crate::pq::loud::{Holder, Loud};
use crate::pq::other::{g8, h, mk, A, AB, AH, AN};
use depm::foo;

// Q0 — baseline: what does the engine say about a by-value Loud parameter dropped at scope end, no glob at all?
pub fn q0_param_drop_baseline(l: Loud) -> bool { let _v = l; false }
// Q0b — baseline: the outer `A` forgets its argument, no glob
pub fn q0b_outer_forget(l: Loud) -> bool { let _v = A(l); false }

// Q1 — RE-EXPORTED enum, payload `Loud`, value arrives as a PARAMETER: rustc constructs `ErP::A(l)` and drops it -> DROP Loud
pub fn q1_reexport_payload_param(l: Loud) -> bool { use crate::pq::pm::ErP::*; let _v = A(l); false }
// Q2 — same with `Box<Loud>` payload
pub fn q2_reexport_box_param(l: Box<Loud>) -> bool { use crate::pq::pm::ErB::*; let _v = AB(l); false }
// Q3 — same with the payload produced by a call (`mk()` returns a Loud)
pub fn q3_reexport_payload_mk() -> bool { use crate::pq::pm::ErP::*; let _v = A(mk()); false }
// Q4 — DIRECT enum glob (not re-exported), payload `Loud`, parameter: pre-existing shape (R2139's exclusion)
pub fn q4_direct_payload_param(l: Loud) -> bool { use crate::pq::zz::ErD::*; let _v = A(l); false }
// Q5 — RE-EXPORTED enum whose payload is a struct that OWNS a Loud (the engine's `owned` closure covers Holder, not ErH)
pub fn q5_reexport_holder_param(h: Holder) -> bool { use crate::pq::pm::ErH::*; let _v = AH(h); false }
// C6 — control: re-exported enum with nothing loud: rustc constructs `ErN::AN(3)`; no Drop runs
pub fn c6_reexport_nothing_loud() -> bool { use crate::pq::pm::ErN::*; let _v = AN(3); false }

// R1 — residual 1: `foo!` is a one-segment macro name this crate ALSO defines (`late.rs`, textually out of scope here); the
// invocation resolves to `depm::foo!` (imported above), whose template calls `g8()` at the call site -> zz::g8 (loud)
pub fn r1_local_macro_name_collides_with_dep() -> bool { use crate::pq::zz::*; foo!() }
// C7 — control: the same macro call with NO body glob: `g8()` in the template is the outer pure `g8`
pub fn c7_dep_macro_no_glob() -> bool { foo!() }

// The by-value `Loud` parameter and the `mk()` return are charged by the engine's own drop model whatever the glob does (q0/q3 read
// `Env` on 0.44.2), so they cannot isolate the glob. These hold the Loud inside a WRAPPER the drop model does not follow:
// Q6 — `Vec<Loud>` parameter, popped and wrapped into the re-exported enum's variant
pub fn q6_reexport_vec_pop(mut v: Vec<Loud>) -> bool { use crate::pq::pm::ErP::*; let _x = A(v.pop().unwrap()); false }
// C6b — the same with NO glob: `A` is the outer forgetting fn (pure in reality)
pub fn c6b_vec_pop_no_glob(mut v: Vec<Loud>) -> bool { let _x = A(v.pop().unwrap()); false }
// Q7 — `Option<Loud>` parameter
pub fn q7_reexport_option(o: Option<Loud>) -> bool { use crate::pq::pm::ErP::*; let _x = A(o.unwrap()); false }
pub fn c7b_option_no_glob(o: Option<Loud>) -> bool { let _x = A(o.unwrap()); false }
// Q8 — `&mut Option<Loud>`, taken
pub fn q8_reexport_take(o: &mut Option<Loud>) -> bool { use crate::pq::pm::ErP::*; let _x = A(o.take().unwrap()); false }
pub fn c8b_take_no_glob(o: &mut Option<Loud>) -> bool { let _x = A(o.take().unwrap()); false }
// Q9 — DIRECT enum (not re-exported), `Vec<Loud>` source: the pre-existing R2139 exclusion shape
pub fn q9_direct_vec_pop(mut v: Vec<Loud>) -> bool { use crate::pq::zz::ErD::*; let _x = A(v.pop().unwrap()); false }
// Q10 — re-exported enum whose payload is a struct OWNING a Loud (Holder is in the engine's `owned` set; ErH is not), Vec source
pub fn q10_reexport_holder_vec(mut v: Vec<Holder>) -> bool { use crate::pq::pm::ErH::*; let _x = AH(v.pop().unwrap()); false }
pub fn c10b_holder_vec_no_glob(mut v: Vec<Holder>) -> bool { let _x = AH(v.pop().unwrap()); false }

// NO GLOB AT ALL — the engine's own drop model over an enum whose variant payload owns a Loud (vein D, not R2143):
// Q11 — the variant constructor written fully qualified; the enum has no `impl Drop`, its payload does
pub fn q11_noglob_enum_payload(mut v: Vec<Loud>) -> bool { let _x = crate::pq::zz::ErD::A(v.pop().unwrap()); false }
// Q12 — the STRUCT twin: a struct literal owning the Loud (Holder is in the engine's `owned` set)
pub fn q12_noglob_struct_payload(mut v: Vec<Loud>) -> bool { let _x = Holder { l: v.pop().unwrap() }; false }

// OVER-HEDGE probes (pure bodies; no ground truth needed): names that are NOT items, written under an UNPLACED glob
// Q13 — a fn PARAMETER used as a method receiver
pub fn q13_param_under_unplaced_glob(v: Vec<u8>) -> bool { use crate::pq::pm::m20::*; v.len() > 0 }
// Q14 — a match-arm BINDING
pub fn q14_match_binding_under_unplaced_glob(o: Option<Vec<u8>>) -> bool { use crate::pq::pm::m20::*; match o { Some(x) => x.len() > 0, None => false } }
// C15 — the same param with a `let` rebinding (a `let` local is in the walk's scope)
pub fn c15_let_local_under_unplaced_glob(v: Vec<u8>) -> bool { use crate::pq::pm::m20::*; let w = v; w.len() > 0 }

// round 2 — `matches!` under an enum glob whose payload owns a Drop: its PATTERN builds no value (C16), but a variant VALUE in
// its guard does (Q17: `A(..)` constructs an `ErP` that drops its Loud at the guard's end)
pub fn c16_matches_pattern_only(e: &crate::pq::pm::ErP) -> bool { use crate::pq::pm::ErP::*; matches!(e, A(_)) }
pub fn q17_matches_guard_value(e: &crate::pq::pm::ErP, mut v: Vec<Loud>) -> bool {
    use crate::pq::pm::ErP::*;
    matches!(e, B if { let _x = A(v.pop().unwrap()); false })
}
