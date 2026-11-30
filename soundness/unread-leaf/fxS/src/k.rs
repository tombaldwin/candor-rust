// a child module with its own `fk`, and module-level bindings a body glob of `zz` shadows
use crate::other::g;
use crate::rd2::*;
use std::fs::metadata;
fn fk() -> bool { false }
// S3: `super::` head
pub fn s3_child_super() -> bool { use super::zz::*; fk() }
// S8: a module-level NAMED `use` of a local item
pub fn s8_modlevel_use() -> bool { use crate::zz::*; g() }
// S9: a module-level named `use` of a CLASSIFIED std fn
pub fn s9_classified() -> bool { use crate::zz::*; metadata("/").is_ok() }
// S13: a module-level glob of a READ module
pub fn s13_outer_glob() -> bool { use crate::zz::*; h() }
// CONTROLS: the same module without a body glob
pub fn ck_local() -> bool { fk() }
pub fn ck_use() -> bool { g() }
pub fn ck_outer_glob() -> bool { h() }
// CONTROL: an explicit `use` in the SAME block as the glob beats the glob
pub fn ck_block_use() -> bool { use crate::zz::*; use crate::other::g; g() }
