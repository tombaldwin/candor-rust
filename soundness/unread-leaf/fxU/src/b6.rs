// U6a: BODY-level globs of the unread module, three spellings
pub fn u6a_bodyglob_crate() -> bool { use crate::zz::*; free_x() }
pub fn u6a_bodyglob_super() -> bool { use super::zz::*; free_y() }
pub fn c_b6_local() -> bool { b6_helper() }
fn b6_helper() -> bool { false }
