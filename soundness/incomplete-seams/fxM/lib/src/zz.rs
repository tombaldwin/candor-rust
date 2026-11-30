pub struct Loud;
impl crate::Sink for Loud { fn put_r2121(&self) -> bool { std::env::var("R2121_PROBE").is_ok() } }
pub fn free_r2121() -> bool { std::env::var("R2121_PROBE").is_ok() }
impl crate::c::Raw { pub fn get_r2121(&self) -> bool { std::env::var("R2121_PROBE").is_ok() } }
pub trait Ext { fn ext_r2121(&self) -> bool; }
impl Ext for crate::Quiet { fn ext_r2121(&self) -> bool { std::env::var("R2121_PROBE").is_ok() } }
pub fn via_root_r2122() -> bool { crate::via_zz_free_r2121() }
