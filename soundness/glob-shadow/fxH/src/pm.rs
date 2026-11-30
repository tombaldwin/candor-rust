#![allow(non_snake_case, dead_code)]
// RE-EXPORTED enums (the h2 shape: `pub use self::error::Error`, then a body glob of `crate::proto::Error::*`)
mod er {
    pub enum Er19 { Io19(u8) }
    // the same shape WITH a loud Drop: the re-export placement must keep this one hedged
    pub enum Er19d { Io19d(u8) }
    impl Drop for Er19d { fn drop(&mut self) { if std::env::var("R2143_PROBE").is_ok() { eprintln!("DROP pm::Er19d"); } } }
}
pub use self::er::Er19;
pub use self::er::Er19d;
// a re-exported MODULE (not an enum): never placed by the enum rule
pub(crate) mod inner20 { pub fn g20() -> bool { std::env::var("R2143_PROBE").is_ok() } }
pub(crate) use self::inner20 as m20;
