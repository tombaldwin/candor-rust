#[cfg(not(windows))] use sqlx_core::c::Raw as T;
#[cfg(windows)] use sqlx_core::a::Raw as T;
pub fn u_alias_c(r: &T) -> bool { r.fetch_all() }
pub fn u_single_c(r: &sqlx_core::c::Raw) -> bool { r.fetch_all() }
pub fn u_single_path_c(r: &sqlx_core::c::Raw) -> bool { sqlx_core::c::Raw::fetch_all(r) }
pub fn u_direct_c() -> bool { sqlx_core::zz::zz_free() }
pub fn u_via_c() -> bool { sqlx_core::via_zz() }
