// P6/P7: `pub(super)` inside a nested module is visible to `outer`'s subtree only
pub mod zi { pub(super) fn q() -> bool { std::env::var("R2139_PROBE").is_ok() } }
use crate::other::q;
// P7 (a cell): `outer` sees `zi::q`, so the body glob beats `outer`'s `use crate::other::q`
pub fn p7_pubsuper_seen() -> bool { use self::zi::*; q() }
