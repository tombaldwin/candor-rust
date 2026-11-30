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

// ---- round 2: payload spellings the lane's `payload_drop_free` must NOT prove ----
mod er_io {
    // std's OWN alias: `Result<T>` here is `Result<T, std::io::Error>`, whose Custom arm owns a `Box<dyn Error>` (user Drop)
    use std::io::Result;
    pub enum ErR { AR(Result<u8>), B }
}
pub use self::er_io::ErR;
mod er_alias {
    // the crate's own `type Result<T> = Result<T, LoudErr>` (declared in `crate::pq::alias`), imported by name
    use crate::pq::alias::Result;
    pub enum ErR2 { AR2(Result<u8>), B }
}
pub use self::er_alias::ErR2;
mod er_dyn {
    use crate::pq::loud::Tr;
    pub enum ErT { AT(Box<dyn Tr>), B }
}
pub use self::er_dyn::ErT;
mod er_gen {
    pub enum ErG<T> { AG(T), B }
}
pub use self::er_gen::ErG;
pub mod sh {
    /// a crate-local struct NAMED like std's `Box`, owning a Loud
    pub struct Box(pub crate::pq::loud::Loud);
}
mod er_sh {
    use super::sh::Box;
    pub enum ErS { AS(Box), B }
}
pub use self::er_sh::ErS;
