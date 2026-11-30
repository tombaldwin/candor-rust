pub mod zz;
#[path = "other_file.rs"]
pub mod pm;
pub use zz::Loud;
pub use zz::free_r2121;
pub trait Sink { fn put_r2121(&self) -> bool; }
pub struct Quiet;
impl Sink for Quiet { fn put_r2121(&self) -> bool { false } }
pub fn via_zz_free_r2121() -> bool { zz::free_r2121() }
pub fn via_zz_method_r2121() -> bool { zz::Loud.put_r2121() }
pub fn via_dyn_r2121(s: &dyn Sink) -> bool { s.put_r2121() }
pub fn via_pm_r2121() -> bool { pm::pm_free_r2121() }
pub struct Holder;
impl Holder { pub fn hold_r2121(&self) -> bool { zz::free_r2121() } }
pub struct Inner;
impl Inner { pub fn leak_r2121(&self) -> bool { std::env::var("R2121_PROBE").is_ok() } }
pub struct WrapD(pub Inner);
impl std::ops::Deref for WrapD { type Target = Inner; fn deref(&self) -> &Inner { &self.0 } }
pub mod a {
    pub struct Raw;
    impl Raw { pub fn get_r2121(&self) -> bool { std::fs::metadata("/").is_ok() } }
}
pub mod c { pub struct Raw; }
