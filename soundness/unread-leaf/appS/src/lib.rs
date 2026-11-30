// The chained consumer of fxS (R2135, a body glob of an unread module) and fxS2 (the R145 copy, an unreadable `include!`).
pub fn a_s1() -> bool { slib::s1_root_crate() }
pub fn a_s3() -> bool { slib::k::s3_child_super() }
pub fn a_s9() -> bool { slib::k::s9_classified() }
pub fn a_s12() -> bool { slib::s12_transitive() }
pub fn a_s14() -> bool { slib::s14_mixed() }
pub fn a_s15() -> bool { s2lib::s15_include_glob() }
pub fn a_pure_s() -> bool { slib::c_plain() }
pub fn a_pure_s2() -> bool { s2lib::c2_plain() }
