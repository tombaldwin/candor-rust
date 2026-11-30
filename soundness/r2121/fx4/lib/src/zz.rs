pub trait Ext { fn ext_r2121(&self) -> Option<String>; }
impl Ext for basea::T { fn ext_r2121(&self) -> Option<String> { std::env::var("R2121_PROBE").ok() } }
