#![allow(dead_code, unused_imports)]
// Residual 2: a DEPENDENCY macro named like a std macro, imported by a named `use`, invoked under a body glob. Its template
// calls `g8()` at the call site -> zz::g8 (loud). The outer `g8` is pure.
use crate::pq::other::g8;
use depm::println;
pub fn r2_dep_macro_named_like_std() -> bool { use crate::pq::zz::*; println!("x") }
// control: no glob -> the template's `g8()` is the outer pure one
pub fn c8_dep_std_named_no_glob() -> bool { println!("x") }
