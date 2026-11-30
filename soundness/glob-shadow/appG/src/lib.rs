// SOUNDNESS R2139 — the chained consumer of fxG, and the DEPENDENCY spelling: a body glob of the dependency's module beats
// this module's named `use` of the dependency's pure twin.
use gshlib::other::g;
pub fn a_t1() -> bool { gshlib::k::t1_named_use() }
pub fn a_t2() -> bool { gshlib::k::t2_classified() }
pub fn a_t4() -> bool { gshlib::k::t4_std_glob() }
pub fn a_t13() -> bool { gshlib::t13_module_head() }
// A20: the glob is of a DEPENDENCY module; the outer binding is this module's `use` of the dependency's pure `g`
pub fn a20_dep_glob() -> bool { use gshlib::zz::*; g() }
// CONTROLS
pub fn a_c1() -> bool { gshlib::k::c1_private() }
pub fn a_c20_no_glob() -> bool { g() }
