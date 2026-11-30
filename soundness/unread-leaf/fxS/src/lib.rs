pub mod zz;
pub mod other;
pub mod rd;
pub mod rd2;
pub mod k;
fn f() -> bool { false }
// S1: `crate::` head
pub fn s1_root_crate() -> bool { use crate::zz::*; f() }
// S2: `self::` head
pub fn s2_root_self() -> bool { use self::zz::*; f() }
// S4: the call in a nested block under the glob
pub fn s4_nested_call() -> bool { use crate::zz::*; { f() } }
// S5: glob and call both in an inner block
pub fn s5_inner_block() -> bool { let x = { use crate::zz::*; f() }; x }
// S6: the call in a closure under the glob
pub fn s6_closure() -> bool { use crate::zz::*; let c = || f(); c() }
// S7: a method body
pub struct S;
impl S { pub fn s7_method(&self) -> bool { use crate::zz::*; f() } }
// S10: a local macro whose expansion is the call, invoked under the glob (macro_rules paths resolve at the call site)
macro_rules! callf { () => { f() }; }
pub fn s10_macro_call() -> bool { use crate::zz::*; callf!() }
// S11: a local macro that MINTS the whole fn, glob and call inside
macro_rules! mkfn { ($n:ident) => { pub fn $n() -> bool { use crate::zz::*; f() } }; }
mkfn!(s11_macro_minted);
// S12: a body glob of a READ module that re-exports the unread one
pub fn s12_transitive() -> bool { use crate::rd::*; f() }
// S14: the call beside a visible effect, so the unit HAS a row on every arm
pub fn s14_mixed() -> bool { let _ = std::fs::metadata("/"); use crate::zz::*; f() }
// CONTROLS — no shadowing possible
pub fn c_plain() -> bool { f() }
pub fn c_block_item() -> bool { use crate::zz::*; fn fb() -> bool { false } fb() }
pub fn c_read_glob() -> bool { use crate::rd2::*; let _ = rd2_only(); f() }
