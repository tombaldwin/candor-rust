// V2: a `pub(super)` named USE — visible in par's subtree only
pub mod zz { pub(super) use crate::loud::g; }
// V11: a `pub(super)` GLOB re-export — visible in par's subtree only
pub mod zg { pub(super) use crate::loud::*; }
use crate::other::g;
pub fn v2_in_par() -> bool { use crate::par::zz::*; g() }
pub fn v11_in_par() -> bool { use crate::par::zg::*; g() }
