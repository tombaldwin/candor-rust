pub mod zz;
pub mod other;
pub mod rd;
pub mod rd2;
pub mod k;
fn f() -> bool { false }
// T12: the R2135 shape on a COMPLETE scan: the module's own item, shadowed by the body glob
pub fn t12_root_item() -> bool { use crate::zz::*; f() }
// T13: a MULTI-segment head: the glob supplies module `other`, beating the crate root's `other`
pub fn t13_module_head() -> bool { use crate::zz::*; other::og() }
// C7: the multi-segment control: no glob
pub fn c7_module_head() -> bool { other::og() }
