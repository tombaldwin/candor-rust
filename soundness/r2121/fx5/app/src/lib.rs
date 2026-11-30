pub fn u_sib_path() -> Option<String> { siblib::c::Raw::new_r2121() }
pub fn u_sib_other() -> bool { siblib::a::Raw::new_r2121() }
pub fn u_sib_method(r: &siblib::c::Raw) -> Option<String> { r.get_r2121() }
