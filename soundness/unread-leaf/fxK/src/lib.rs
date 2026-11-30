cfg_if::cfg_if! { if #[cfg(unix)] { pub mod zz; } else { pub mod zz; } }
pub mod vis;
use zz::*;
// U10: module-level glob of a cfg_if!-declared unread module, bare
pub fn u10_cfgif_glob() -> bool { free_k() }
pub trait Loud3 { fn go(&self) -> bool; }
// R2131: dyn dispatch, one visible pure implementor, the effectful one in the cfg_if!-declared unread file
pub fn via_fwd3(w: &dyn Loud3) -> bool { w.go() }
