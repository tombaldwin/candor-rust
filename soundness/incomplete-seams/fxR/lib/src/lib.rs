pub mod a {
    pub struct Plain;
    impl Plain { pub fn get_r2124(&self) -> bool { std::fs::metadata("/").is_ok() } }
}
pub mod c {
    pub struct Raw;
    impl Raw { pub fn get_r2124(&self) -> bool { std::env::var("R2121_PROBE").is_ok() } }
}
pub use c::Raw as Other;
