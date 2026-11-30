fn fk() -> bool { false }
// S17: `super::` head from a child module, shadowing the child's `fk`
pub fn s17_include_super() -> bool { use super::gen::*; fk() }
pub fn c2_kid_plain() -> bool { fk() }
