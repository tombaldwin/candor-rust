// The CONSUMER face of each producer cell: a chained consumer joins the producer's row for the unit it calls.
pub fn a_u01() -> bool { ulib::u1_modglob() }
pub fn a_u02() -> bool { ulib::m::u2_sibling_glob() }
pub fn a_u09() -> bool { ulib::t9::u9_transitive() }
pub fn a_u06a() -> bool { ulib::b6::u6a_bodyglob_crate() }
pub fn a_u13() -> bool { ulib::t13::u13_minted() }
pub fn a_u05() -> bool { rootlib::zz::u5_crate() }
pub fn a_u04() -> bool { rootlib::kid::u4_modglob() }
pub fn a_u07() -> bool { qlib::u7_include() }
pub fn a_u08() -> bool { qlib::kid8::u8_include_glob() }
pub fn a_u10() -> bool { klib::u10_cfgif_glob() }
pub fn a_u11() -> bool { ilib::user::u11_path_glob() }
pub fn a_fwd3(w: &dyn klib::Loud3) -> bool { w.go() }
// MIXED: the producer unit has a row (a visible Fs), so the consumer JOINS it rather than missing
pub fn a_m01() -> bool { ulib::u1_mixed() }
pub fn a_m05() -> bool { rootlib::zz::u5_mixed() }
pub fn a_m07() -> bool { qlib::u7_mixed() }
// pure twins: a consumer of a producer unit that is pure on every arm
pub fn a_pure_u() -> bool { ulib::o::o_local() }
pub fn a_pure_root() -> bool { rootlib::kid::c_kid_local() }
