#![allow(non_snake_case, dead_code)]
// RE-EXPORTED enums (the h2 shape): none has `impl Drop`, but a variant PAYLOAD may own a loud Drop
mod er {
    use crate::pq::loud::{Holder, Loud};
    /// variant holds a Loud directly
    pub enum ErP { A(Loud), B }
    /// variant holds a Box<Loud>
    pub enum ErB { AB(Box<Loud>), B }
    /// variant holds a struct that owns a Loud
    pub enum ErH { AH(Holder), B }
    /// control: nothing loud anywhere
    pub enum ErN { AN(u32), B }
}
pub use self::er::{ErB, ErH, ErN, ErP};
// a re-exported MODULE (never placed by the enum rule): a glob of it stays UNPLACED
pub(crate) mod inner20 { pub fn g20() -> bool { false } }
pub(crate) use self::inner20 as m20;
