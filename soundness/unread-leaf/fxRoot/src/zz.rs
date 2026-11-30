// U5: qualified root spellings
pub fn u5_crate() -> bool { crate::root_eff() }
pub fn u5_super() -> bool { super::root_eff() }
pub fn u5_use() -> bool { use crate::root_eff; root_eff() }
// U3: body-level `use super::*;`
pub fn u3_superglob() -> bool { use super::*; root_eff() }
// controls: a child's own local fn, prelude
pub fn c_local_only() -> bool { helper() }
fn helper() -> bool { false }
pub fn c_prelude(v: Vec<u8>) -> usize { drop(v); size_of::<u8>() }
// U5 MIXED: a qualified root call beside a visible effect
pub fn u5_mixed() -> bool { let _ = std::fs::metadata("/"); crate::root_eff() }
