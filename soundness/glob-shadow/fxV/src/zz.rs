// P1: a PRIVATE `use` of a loud fn: a sibling's glob of zz does NOT import it
use crate::loud::g;
// P3: a PRIVATE child module with a pub fn: a sibling's glob of zz does NOT import `other`
mod other { pub fn og() -> bool { std::env::var("R2139_PROBE").is_ok() } }
// P4: a PUB re-export: the glob DOES import it
pub use crate::loud::h;
// P9: a PUB module rename: the glob imports `ld`
pub use crate::loud as ld;
pub fn keep() -> bool { g() && other::og() }
