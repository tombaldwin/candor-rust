pub mod zz;
pub trait Sink { fn put_r2121(&self) -> Option<String>; }
pub struct Quiet;
impl Sink for Quiet { fn put_r2121(&self) -> Option<String> { None } }
pub trait Lone { fn lone_r2121(&self) -> Option<String>; }
pub struct Closed;
impl Closed { pub fn closed_r2121(&self) -> u8 { 1 } }
pub fn via_zz_r2121() -> Option<String> { zz::Loud.put_r2121() }
pub fn via_zz_free_r2121() -> Option<String> { zz::free_r2121() }
pub struct Holder;
impl Holder { pub fn hold_r2121(&self) -> Option<String> { zz::free_r2121() } }
