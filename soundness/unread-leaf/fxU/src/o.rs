// OUTSIDE supply(zz): no glob of zz reaches this module; nothing here may be hedged by the rule
pub fn o_local() -> bool { o_helper() }
fn o_helper() -> bool { false }
pub fn o_prelude(v: Vec<u8>) -> usize { drop(v); 0 }
