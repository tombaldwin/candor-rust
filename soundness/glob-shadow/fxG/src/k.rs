// R2139 — module-level bindings a BODY-level glob shadows (rustc: the block's glob is an inner scope).
use crate::other::{g, pv, mt, gc, var};
use crate::other::g2 as gr;
use crate::rd2::*;
use std::fs::metadata;
// T1: a module-level NAMED `use` of a local fn
pub fn t1_named_use() -> bool { use crate::zz::*; g() }
// T2: a module-level named `use` of a CLASSIFIED std fn
pub fn t2_classified() -> bool { use crate::zz::*; metadata("/").is_ok() }
// T3: a module-level RENAMED `use` (`g2 as gr`), the glob supplies `gr`
pub fn t3_renamed_use() -> bool { use crate::zz::*; gr() }
// T4: a body glob of a STD module over a module-level `use` of a local fn
pub fn t4_std_glob() -> bool { use std::env::*; var("R2139_PROBE").is_ok() }
// T5: the outer binding is a `use` in an ENCLOSING BLOCK, not the module
pub fn t5_block_use() -> bool { use crate::other::g; { use crate::zz::*; g() } }
// T6: a module-level GLOB (`rd2::*` supplies `h`) under a body glob that also supplies it
pub fn t6_modlevel_glob() -> bool { use crate::zz::*; h() }
// T7: a local macro whose expansion is the call, invoked under the glob (macro_rules item paths resolve at the call site)
macro_rules! callg { () => { g() }; }
pub fn t7_macro() -> bool { use crate::zz::*; callg!() }
// T8: the outer binding is a `let` closure in the enclosing block
pub fn t8_let_closure() -> bool { let lc = || false; { use crate::zz::*; lc() } }
// T9: the PRELUDE `drop` under a glob that supplies `drop`
pub fn t9_prelude() -> bool { use crate::zz::*; drop(0u8) }
// T10: a pub(crate) glob member over a module-level use
pub fn t10_pubcrate() -> bool { use crate::zz::*; gc() }
// T11: a glob of a READ module that RE-EXPORTS `zz` by glob
pub fn t11_transitive() -> bool { use crate::rd::*; g() }
// T14: the outer binding is the fn's own PARAMETER
pub fn t14_param(g: fn() -> bool) -> bool { use crate::zz::*; let _ = g; g() }
// T15: the call is in a NESTED fn under the glob (an item in the glob's block sees the block's imports)
pub fn t15_nested_fn() -> bool { use crate::zz::*; fn inner() -> bool { g() } inner() }
// CONTROLS — the outer binding wins
// C1: the glob's member is PRIVATE to `zz`, so the glob does not import it
pub fn c1_private() -> bool { use crate::zz::*; pv() }
// C2: the glob supplies `mt` only in the TYPES namespace (a module); the call is a value
pub fn c2_types_ns() -> bool { use crate::zz::*; mt() }
// C3: an explicit `use` in the SAME block beats the glob
pub fn c3_same_block() -> bool { use crate::zz::*; use crate::other::g; g() }
// C4: an explicit `use` in a NESTED block beats the outer glob
pub fn c4_nested_use() -> bool { use crate::zz::*; { use crate::other::g; g() } }
// C5: a body glob of a module that does not supply the name
pub fn c5_glob_lacks() -> bool { use crate::rd2::*; g() }
// C6: no body glob
pub fn c6_no_glob() -> bool { g() }
// C8: a `let` in the glob's OWN block, before the call, beats the glob
pub fn c8_same_block_let() -> bool { use crate::zz::*; let lc = || false; lc() }
// C9: a `std::fs` glob does not export `g`
pub fn c9_std_fs_lacks() -> bool { use std::fs::*; let _: Option<File> = None; g() }
// C10: a `std::process` glob does not export `g` either
pub fn c10_std_other() -> bool { use std::process::*; let _ = id; g() }
// C11: the nested fn binds `g` itself, which beats the enclosing block's glob
pub fn c11_nested_own_use() -> bool { use crate::zz::*; fn inner() -> bool { use crate::other::g; g() } inner() }
// C12: a glob of an ENUM supplies only its variants, whose constructors run nothing: rustc builds `Ev::g(1)` here (the glob beats
// the outer `use crate::other::g`), and no effect can hide behind it
#[allow(non_camel_case_types, dead_code)]
pub enum Ev { g(u8), lc }
pub fn c12_enum_glob() -> bool { use self::Ev::*; matches!(g(1), g(1)) && false }
