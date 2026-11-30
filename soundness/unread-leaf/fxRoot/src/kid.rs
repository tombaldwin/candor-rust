use crate::*;
// U4: module-level `use crate::*;` in a child, bare
pub fn u4_modglob() -> bool { root_eff() }
pub fn c_kid_local() -> bool { kid_helper() }
fn kid_helper() -> bool { false }
