#![allow(dead_code, non_camel_case_types, unused_imports, non_snake_case, unused_variables)]
// SOUNDNESS R2143 — the outer bindings are module-level named `use`s of `other`'s PURE items; each body glob of `zz` (or of an enum)
// supplies a same-named LOUD one, and rustc resolves the name INTO the glob in every position below (EXECUTED, `bin/run.rs`).
use crate::X;
use crate::other::{g8, g8c, g12, gu12, g20, S10b, D11, S13, Tr14, Tr16, S17f, S18, U33, Io19, Io19d, Tr27};
fn mk15<T: Default>() -> T { T::default() }

// TRUE CELLS — each prints `true` (or `DROP zz::..` on stderr) with R2143_PROBE set
// E8a — a same-crate macro calls its metavariable (hedged since R2139; kept as the reference)
pub fn e8a_local_macro() -> bool { use crate::zz::*; callit!(g8) }
// E8b — a DEPENDENCY macro calls its metavariable
pub fn e8b_dep_macro_metavar() -> bool { use crate::zz::*; depm::callx!(g8) }
// E8c — a DEPENDENCY macro whose TEMPLATE names `g8c` unqualified
pub fn e8c_dep_macro_template() -> bool { use crate::zz::*; depm::callg8c_ext!() }
// E8d — a DEPENDENCY macro that places its argument in value position (a unit struct with a loud Drop)
pub fn e8d_dep_macro_value() -> bool { use crate::zz::*; depm::bindv!(S10b); false }
// E10b — a unit-struct VALUE whose glob type has a loud Drop (the outer type's Drop is pure)
pub fn e10b_unit_struct_value() -> bool { use crate::zz::*; let _s = S10b; false }
// E11 — a TYPE position: the annotation picks zz's `Default`
pub fn e11_type_annotation() -> bool { use crate::zz::*; let d: D11 = Default::default(); d.0 }
// E12a/b — a fn item used as a VALUE
pub fn e12a_fn_value_local() -> bool { use crate::zz::*; let f = g12; f() }
pub fn e12b_fn_value_map() -> bool { use crate::zz::*; [0u8].into_iter().map(gu12).any(|b| b) }
// E13 — a STRUCT LITERAL (its Drop runs at scope end)
pub fn e13_struct_literal() -> bool { use crate::zz::*; let _s = S13 { a: 1 }; false }
// E14 — the TRAIT of a qualified path `<X as Tr14>::m14()`
pub fn e14_qself_trait() -> bool { use crate::zz::*; <X as Tr14>::m14() }
// E15 — a TURBOFISH type argument
pub fn e15_turbofish() -> bool { use crate::zz::*; mk15::<D11>().0 }
// E16 — a trait-object TYPE (`dyn Tr16`)
pub fn e16_dyn_trait() -> bool { use crate::zz::*; let t: &dyn Tr16 = &X; t.m16() }
// E17f — an implicit format CAPTURE (`{S17f}` names the glob's unit struct, whose Display reads the environment)
pub fn e17f_format_capture() -> bool { use crate::zz::*; format!("{S17f}") == "LOUD" }
// E18 — an ENUM glob whose enum has a loud Drop: the unit variant's value drops an `E18`
pub fn e18_enum_glob_drop() -> bool { use crate::zz::E18::*; let _v = S18; false }
// E19d — the same through a RE-EXPORTED enum (`pm::Er19d` is `pub use self::er::Er19d`)
pub fn e19d_reexported_enum_drop() -> bool { use crate::pm::Er19d::*; let _e = Io19d(1); false }
// E20 — a glob of a RE-EXPORTED MODULE (`pm::m20` is `pub use self::inner20 as m20`)
pub fn e20_reexported_module() -> bool { use crate::pm::m20::*; g20() }
// E21 — a same-crate macro TEMPLATE names an item (`S10b`), resolved at the call site
pub fn e21_local_template_value() -> bool { use crate::zz::*; let _s = mk21!(); false }
// E22 — a same-crate macro places its argument in value position
pub fn e22_local_macro_value() -> bool { use crate::zz::*; let22!(S10b); false }
// E24 — the MACRO NAME itself comes from the glob (`zz` re-exports `zmac24` as `mac24`; an outer `mac24` beside it is E0659, so
// the glob is its only binding)
pub fn e24_macro_name() -> bool { use crate::zz::*; mac24!() }
// E27 — a body-local `impl` of the glob's TRAIT: `Y::m27()` runs zz's provided method
pub fn e27_local_impl_trait() -> bool { use crate::zz::*; struct Y; impl Tr27 for Y {} Y::m27() }

// CONTROLS — each prints `false` and nothing on stderr
// C19 — a RE-EXPORTED enum with no Drop: its variant constructor runs nothing
pub fn c19_reexported_enum() -> bool { use crate::pm::Er19::*; let _e = Io19(1); false }
// C31 — a glob of a read module that binds none of the names written
pub fn c31_glob_lacks_names() -> bool { use crate::zz::*; let v: Vec<u8> = Vec::new(); v.len() > 0 }
// C32 — std macros and a capture of a LOCAL under the glob
pub fn c32_std_macros_local_capture() -> bool { use crate::zz::*; let x = 1; format!("{x}{}", vec![2u8].len()).len() > 5 }
// C33 — an enum glob (no Drop) in value, call and pattern positions
pub fn c33_enum_glob_values() -> bool { use crate::zz::E33::*; let _v = U33; match W33(1) { U33 => false, W33(_) => false } }
// C34 — a dependency macro under an enum glob (no Drop) that does not supply `g8`
pub fn c34_dep_macro_enum_glob() -> bool { use crate::zz::E33::*; depm::callx!(g8) }
