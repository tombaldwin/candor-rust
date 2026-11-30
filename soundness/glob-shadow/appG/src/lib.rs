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
// Fable's Q cells (R2139 round 2): `depa` has NO report (unchained), `gshlib` is chained
pub mod q {
    use depa::g;
    // Q1: the outer binding is the UNCHAINED dep; the body glob is the CHAINED dep's module, which supplies `g`
    pub fn q1_outer_unchained_glob_chained() -> bool { use gshlib::zz::*; g() }
    // Q2: control, the unchained dep alone
    pub fn q2_outer_unchained() -> bool { g() }
    pub mod m2 {
        use gshlib::other::g;
        // Q3: the outer binding is the chained dep's pure fn; the body glob is of the UNCHAINED dep, which has no `g` of its own
        // beyond the one it exports (`depa::g`, pure)
        pub fn q3_glob_unchained() -> bool { use depa::*; g() }
    }
}
