pub mod gen;
pub mod kid;
fn f() -> bool { false }
// S15: a body glob of a module whose items an unreadable `include!` supplies, shadowing the enclosing `f`
pub fn s15_include_glob() -> bool { use crate::gen::*; f() }
// S16: the same glob, a name only the included text supplies (nothing resolves it)
pub fn s16_include_unresolved() -> bool { use crate::gen::*; gen_only() }
// CONTROL: no glob
pub fn c2_plain() -> bool { f() }
