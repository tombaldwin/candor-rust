use crate::other::{g, h, og, q};
use crate::other;
// CONTROLS — the glob does not import the name, the outer pure binding runs
pub fn p1_priv_use() -> bool { use crate::zz::*; g() }
pub fn p2_priv_glob() -> bool { use crate::zz2::*; g() }
pub fn p3_priv_mod() -> bool { use crate::zz::*; other::og() }
pub fn p5_pub_glob_priv_fn() -> bool { use crate::zz3::*; g() }
// P6: `zi::q` is `pub(super)` (visible in `outer` only); `k` is outside it
pub fn p6_pubsuper_unseen() -> bool { use crate::outer::zi::*; q() }
pub fn c_none() -> bool { g() && h() && og() }
// CELLS — the glob imports the name
pub fn p4_pub_use() -> bool { use crate::zz::*; h() }
pub fn p9_pub_mod_rename() -> bool { use crate::zz::*; ld::og() }
