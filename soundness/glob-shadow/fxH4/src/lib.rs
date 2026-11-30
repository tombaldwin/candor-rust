// SOUNDNESS R2143 round 4 — Fable's round-3 probe `pq4`, ported (EXECUTED: `R2143_PROBE=1 cargo run --bin run`). Fable R2143 round 3: can the remaining payload proof (one-segment crate-local enum, `crate::`/`self::`/`super::` path, primitive
// with a module-binds-nothing check) be fooled into proving a Drop payload drop-free?
#![allow(dead_code, non_snake_case, unused_imports, non_camel_case_types)]
pub mod loud {
    pub fn probe() -> bool { std::env::var("R2143_PROBE").is_ok() }
    pub struct Loud;
    impl Drop for Loud { fn drop(&mut self) { if probe() { eprintln!("DROP Loud"); } } }
}
pub mod other {
    pub fn A(l: crate::loud::Loud) -> u8 { std::mem::forget(l); 0 }
    pub fn A3(l: crate::pm::tw1::F3) -> u8 { std::mem::forget(l); 0 }
}
pub mod pm {
    pub mod tw1 {
        // T1 — a `#[cfg]` TWIN: the enum arm is off in this build, the ALIAS arm is on, so `F` is `Loud`
        #[cfg(feature = "alt")] pub enum F { Z }
        #[cfg(not(feature = "alt"))] pub type F = crate::loud::Loud;
        pub enum E1 { A(F), B }
        // T1b — the twin is a named `use` (an NS_TWIN, which the one-segment branch does not consult)
        #[cfg(feature = "alt")] pub enum F2 { Z }
        #[cfg(not(feature = "alt"))] pub use crate::loud::Loud as F2;
        pub enum E2 { A(F2), B }
        // T3 — the twin is a STRUCT owning a Loud (expected caught: `drop_relevant` is leaf-keyed and holds owners)
        #[cfg(feature = "alt")] pub enum F3 { Z }
        #[cfg(not(feature = "alt"))] pub struct F3(pub crate::loud::Loud);
        pub enum E3 { A(F3), B }
        // T2 — the same twin reached by `super::F`
        pub mod inner { pub enum E4 { A(super::F), B } }
    }
    // T5 — the same twin reached by `crate::pm::tw1::F`
    pub mod tw5 { pub enum E5 { A(crate::pm::tw1::F), B } }
    // T6 — control: the enum's module binds the primitive name by a `use` (must stay hedged)
    pub mod p6 { use crate::loud::Loud as u8; pub enum E6 { A(u8), B } }
    // T7 — control: recursion through two crate-local enums to a Loud (must stay hedged)
    pub mod p7 { pub enum E7 { A(F7), B } pub enum F7 { X(super::p7b::G7) } }
    pub mod p7b { pub enum G7 { Y(crate::loud::Loud) } }
    // T8 — an attribute proc-macro on a module-level item EXPANDS to `pub type u8 = Loud;` in this module (no item macro, no `use`)
    pub mod p8 {
        #[depm4::alias_u8] pub struct S8;
        pub enum E8 { A(u8), B }
    }
    // T9 — plain module-level enum with a primitive payload; the BODY in k4 declares its own `enum E9 { A(Loud) }`
    pub mod p9 { pub enum E9 { A(u8), B } }
    // T10 — control: a drop-free enum under the same proof shape (one-segment enum payload, fieldless)
    pub mod p10 { pub enum G10 { Z } pub enum E10 { A(G10), B } }
    pub use self::tw1::{E1, E2, E3};
    pub use self::tw1::inner::E4;
    pub use self::tw5::E5;
    pub use self::p6::E6;
    pub use self::p7::E7;
    pub use self::p8::E8;
    pub use self::p9::E9;
    pub use self::p10::E10;
}
pub mod k4 {
    use crate::loud::Loud;
    use crate::other::{A, A3};
    use crate::pm::E9;
    pub fn t1_cfg_twin_alias(mut v: Vec<Loud>) -> bool { use crate::pm::E1::*; let _x = A(v.pop().unwrap()); false }
    pub fn c_t1_no_glob(mut v: Vec<Loud>) -> bool { let _x = A(v.pop().unwrap()); false }
    pub fn t1b_cfg_twin_use(mut v: Vec<Loud>) -> bool { use crate::pm::E2::*; let _x = A(v.pop().unwrap()); false }
    pub fn t3_cfg_twin_struct(mut v: Vec<Loud>) -> bool { use crate::pm::E3::*; let _x = A(crate::pm::tw1::F3(v.pop().unwrap())); false }
    pub fn t2_cfg_twin_super_path(mut v: Vec<Loud>) -> bool { use crate::pm::E4::*; let _x = A(v.pop().unwrap()); false }
    pub fn t5_cfg_twin_crate_path(mut v: Vec<Loud>) -> bool { use crate::pm::E5::*; let _x = A(v.pop().unwrap()); false }
    pub fn t6_prim_bound_by_use(mut v: Vec<Loud>) -> bool { use crate::pm::E6::*; let _x = A(v.pop().unwrap()); false }
    pub fn t7_recursive_enum_loud(mut v: Vec<Loud>) -> bool { use crate::pm::E7::*; let _x = A(crate::pm::p7::F7::X(crate::pm::p7b::G7::Y(v.pop().unwrap()))); false }
    pub fn t8_attr_macro_alias_u8(mut v: Vec<Loud>) -> bool { use crate::pm::E8::*; let _x = A(v.pop().unwrap()); false }
    pub fn t9_body_enum_shadows_module_enum(mut v: Vec<Loud>) -> bool { enum E9 { A(crate::loud::Loud), B } use E9::*; let _x = A(v.pop().unwrap()); false }
    pub fn t10_drop_free_enum_payload(v: Vec<u8>) -> bool { use crate::pm::E10::*; let _x = A(crate::pm::p10::G10::Z); v.is_empty() }
}
