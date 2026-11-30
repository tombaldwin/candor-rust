impl crate::c::Raw {
    pub fn new_r2121() -> Option<String> { std::env::var("R2121_PROBE").ok() }
    pub fn get_r2121(&self) -> Option<String> { std::env::var("R2121_PROBE").ok() }
}
