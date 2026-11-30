pub trait Ext { fn ext_r2125(&self) -> bool; }
impl Ext for basea::Thing { fn ext_r2125(&self) -> bool { std::env::var("R2121_PROBE").is_ok() } }
