pub fn u_union_dyn(s: &dyn unilib::Sink) -> Option<String> { s.put_r2121() }
pub fn u_union_gen<T: unilib::Sink>(s: &T) -> Option<String> { s.put_r2121() }
pub fn u_lone_dyn(s: &dyn unilib::Lone) -> Option<String> { s.lone_r2121() }
pub fn u_closed(c: &unilib::Closed) -> u8 { c.closed_r2121() }
pub fn u_closed_path(c: &unilib::Closed) -> u8 { unilib::Closed::closed_r2121(c) }
pub fn u_via_zz() -> Option<String> { unilib::via_zz_r2121() }
pub fn u_via_zz_free() -> Option<String> { unilib::via_zz_free_r2121() }
pub fn u_holder(h: &unilib::Holder) -> Option<String> { h.hold_r2121() }
pub fn u_zz_direct() -> Option<String> { unilib::zz::free_r2121() }
