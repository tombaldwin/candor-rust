pub mod a {
    pub struct Raw;
    impl Raw {
        pub fn new_r2121() -> bool { std::fs::metadata("/").is_ok() }
        pub fn get_r2121(&self) -> bool { std::fs::metadata("/").is_ok() }
    }
}
pub mod c {
    pub struct Raw;
}
mod zz;
