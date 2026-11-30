// P2: a PRIVATE glob of a loud module: a sibling's glob of zz2 does NOT re-import loud's names
use crate::loud::*;
pub fn keep2() -> bool { g() }
