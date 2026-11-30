#![allow(dead_code)]
// a crate-local `macro_rules! foo` that is textually scoped to THIS file only (no `#[macro_use]` on `mod late`); its template
// calls the PURE `h()`. The lane's crate-wide `local_macros` sees it under the name `foo`.
macro_rules! foo { () => { crate::pq::other::h() }; }
pub fn uses_local_foo() -> bool { foo!() }
