// V1: `pub(in crate::a)` fn — visible to a's subtree only
pub mod zz { pub(in crate::a) fn g() -> bool { std::env::var("R2139_PROBE").is_ok() } }
// V9: `pub(in crate::a)` USE
pub mod zz2 { pub(in crate::a) use crate::loud::h; }
pub mod k {
    use crate::other::{g, h};
    pub fn v1_in_scope() -> bool { use crate::a::zz::*; g() }
    pub fn v9_in_scope_use() -> bool { use crate::a::zz2::*; h() }
}
// V10: a DIAMOND — `top` globs `outside_via` (outside a: cannot see src::g) and `via_in` (inside a: can)
pub mod src { pub(in crate::a) fn g() -> bool { std::env::var("R2139_PROBE").is_ok() } }
pub mod via_in { pub use crate::a::src::*; }
pub mod top { pub use crate::outside_via::*; pub use crate::a::via_in::*; }
pub mod k3 { use crate::other::g; pub fn v10_diamond() -> bool { use crate::a::top::*; g() } }
// V10 REVERSED: the same diamond with the two globs written in the other order (an order-dependent resolver read one of them)
pub mod top_rev { pub use crate::a::via_in::*; pub use crate::outside_via::*; }
pub mod k4 { use crate::other::g; pub fn v10_diamond_rev() -> bool { use crate::a::top_rev::*; g() } }
