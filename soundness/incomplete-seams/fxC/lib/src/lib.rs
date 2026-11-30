pub mod a {
    pub struct Raw;
    impl Raw { pub fn fetch_all(&self) -> bool { std::fs::metadata("/").is_ok() } }
}
pub mod c { pub struct Raw; }
pub mod zz;
pub fn via_zz() -> bool { zz::zz_free() }
