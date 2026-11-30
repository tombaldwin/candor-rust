// SOUNDNESS R2139 (Fable's round-2 probe `pv`/`pv2`): visibility, cycles, chains, type-only explicit bindings and the
// glob DIAMOND in both orders. EXECUTED: `R2139_PROBE=executed cargo run --offline --bin run` prints each cell's truth.
#![allow(dead_code, unused_imports, non_camel_case_types, non_snake_case)]
pub mod loud;
pub mod other;
pub mod a;
pub mod par;
pub mod outside_via;
pub mod k;
pub mod ca { pub use crate::cb::*; }
pub mod cb { pub use crate::ca::*; pub fn g() -> bool { std::env::var("R2139_PROBE").is_ok() } }
pub mod cc { pub use crate::cd::*; }
pub mod cd { pub use crate::cc::*; }
pub(crate) mod pcm { pub use crate::loud::g; }
pub mod zzc { pub use crate::pcm::*; }
mod pcm2 { pub(crate) use crate::loud::h; }
pub mod zzc2 { pub use crate::pcm2::*; }
// V5: an explicit PRIVATE `use` in the module beside a PUB glob that also supplies the name
pub mod zzs { pub use crate::loud::*; use crate::other::g; pub fn keep() -> bool { g() } }
// V6: the module's explicit binding of `g` is a TYPE only; the VALUE `g` comes through its pub glob
pub mod zzt { pub struct g {} pub use crate::loud::*; }
pub mod zzt2 { struct g {} pub use crate::loud::*; pub fn keep() -> g { g {} } }
pub mod zzS { pub struct S; impl S { pub fn new() -> bool { std::env::var("R2139_PROBE").is_ok() } } }
pub mod zzp { pub(self) use crate::loud::g; pub fn keep() -> bool { g() } }
