use mlib::Sink;
use mlib::zz::Ext;
pub fn u_zz_direct() -> bool { mlib::zz::free_r2121() }
pub fn u_reexport_free() -> bool { mlib::free_r2121() }
pub fn u_via_free() -> bool { mlib::via_zz_free_r2121() }
pub fn u_via_method() -> bool { mlib::via_zz_method_r2121() }
pub fn u_via_dyn() -> bool { mlib::via_dyn_r2121(&mlib::zz::Loud) }
pub fn u_holder(h: &mlib::Holder) -> bool { h.hold_r2121() }
pub fn u_holder_path(h: &mlib::Holder) -> bool { mlib::Holder::hold_r2121(h) }
pub fn u_loud_typed(l: &mlib::zz::Loud) -> bool { l.put_r2121() }
pub fn u_loud_reexport(l: &mlib::Loud) -> bool { l.put_r2121() }
pub fn u_loud_let() -> bool { let l: mlib::zz::Loud = mlib::zz::Loud; l.put_r2121() }
pub fn u_loud_ctor() -> bool { mlib::zz::Loud.put_r2121() }
pub struct Hold { pub f: mlib::zz::Loud }
impl Hold { pub fn u_field(&self) -> bool { self.f.put_r2121() } }
pub fn u_dyn(s: &dyn mlib::Sink) -> bool { s.put_r2121() }
pub fn u_gen<T: mlib::Sink>(s: &T) -> bool { s.put_r2121() }
pub fn u_deref(w: &mlib::WrapD) -> bool { w.leak_r2121() }
pub fn u_sib_method(r: &mlib::c::Raw) -> bool { r.get_r2121() }
pub fn u_sib_path(r: &mlib::c::Raw) -> bool { mlib::c::Raw::get_r2121(r) }
#[cfg(not(windows))] use mlib::c::Raw as T;
#[cfg(windows)] use mlib::a::Raw as T;
pub fn u_alias(r: &T) -> bool { r.get_r2121() }
pub fn u_pm() -> bool { mlib::via_pm_r2121() }
pub fn u_pm_direct() -> bool { mlib::pm::pm_free_r2121() }
pub fn u_ext(q: &mlib::Quiet) -> bool { q.ext_r2121() }
pub fn u_via_root() -> bool { mlib::zz::via_root_r2122() }
