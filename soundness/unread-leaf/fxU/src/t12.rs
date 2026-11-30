use crate::zz::*;
// U12: an associated call on a type the unread module declares, reached by glob
pub fn u12_assoc() -> bool { Thing::make() }
