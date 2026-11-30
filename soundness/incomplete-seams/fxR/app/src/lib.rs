#[cfg(not(windows))] use rlib::Other as T;
#[cfg(windows)] use rlib::a::Plain as T;
pub fn u_alias_renamed(r: &T) -> bool { r.get_r2124() }
pub fn u_single_renamed(r: &rlib::Other) -> bool { r.get_r2124() }
