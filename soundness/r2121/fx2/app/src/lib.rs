pub fn u_deref_leak(w: &wraplib::WrapD) -> Option<String> { w.leak_r2121() }
pub fn u_deref_quiet(w: &wraplib::WrapD) -> u8 { w.quiet_r2121() }
pub fn u_plain_size(p: &wraplib::Plain) -> usize { p.size_r2121() }
pub fn u_dyn_put(s: &dyn wraplib::Sink) { s.put(); }
pub struct Mine(pub wraplib::WrapD);
impl std::ops::Deref for Mine {
    type Target = wraplib::WrapD;
    fn deref(&self) -> &wraplib::WrapD { &self.0 }
}
pub fn u_own_deref(m: &Mine) -> Option<String> { m.leak_r2121() }
use wraplib::WrapD as Wd;
pub fn u_import_alias(w: &Wd) -> Option<String> { w.leak_r2121() }
pub fn u_plain_path(p: &wraplib::Plain) -> usize { wraplib::Plain::size_r2121(p) }
