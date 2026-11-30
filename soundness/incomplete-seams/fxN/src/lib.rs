pub mod deep;
use deep::inner::f_r2122 as g_r2122;
pub fn via_deep_r2122() -> bool { deep::inner::f_r2122() }
pub fn via_use_r2122() -> bool { g_r2122() }
pub fn via_crate_r2122() -> bool { crate::deep::inner::f_r2122() }
pub fn via_glob_r2122() -> bool { use deep::inner::*; f_r2122() }
