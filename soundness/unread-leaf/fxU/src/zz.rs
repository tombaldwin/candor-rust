pub fn free_g() -> bool { std::env::var("R2130_PROBE").is_ok() }
pub fn free_s() -> bool { std::env::var("R2130_PROBE").is_ok() }
pub fn free_t() -> bool { std::env::var("R2130_PROBE").is_ok() }
pub fn free_x() -> bool { std::env::var("R2130_PROBE").is_ok() }
pub fn free_y() -> bool { std::env::var("R2130_PROBE").is_ok() }
pub struct Thing;
impl Thing { pub fn make() -> bool { std::env::var("R2130_PROBE").is_ok() } }
macro_rules! mint { ($n:ident) => { pub fn $n() -> bool { std::env::var("R2130_PROBE").is_ok() } }; }
mint!(minted_f);
