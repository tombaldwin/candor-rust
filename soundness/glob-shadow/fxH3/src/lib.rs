// SOUNDNESS R2143 round 3 — Fable's round-2 probe `pq3`, ported: a crate with NO type named `Result` (b1 io::Result, b3
// thread::Result payloads) and a crate-root `#[macro_use] extern crate depm` (a4). EXECUTED: `R2143_PROBE=1 cargo run --bin run`.
// Fable R2143 round 2 (a): a crate-root `#[macro_use] extern crate` whose dependency exports a macro named `matches` — the
// macro_use prelude outranks std's prelude, so a bare `matches!` here is depm's, whose template EVALUATES its "pattern" tokens.
#![allow(dead_code, non_snake_case, unused_imports)]
#[macro_use]
extern crate depm;
pub mod loud {
    pub fn probe() -> bool { std::env::var("R2143_PROBE").is_ok() }
    pub struct Loud;
    impl Drop for Loud { fn drop(&mut self) { if probe() { eprintln!("DROP Loud"); } } }
    #[derive(Debug)]
    pub struct LoudErr;
    impl std::fmt::Display for LoudErr { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("louderr") } }
    impl std::error::Error for LoudErr {}
    impl Drop for LoudErr { fn drop(&mut self) { if probe() { eprintln!("DROP LoudErr"); } } }
}
pub mod other {
    pub fn A(l: crate::loud::Loud) -> u8 { std::mem::forget(l); 0 }
    pub fn AN(_x: u32) -> u8 { 0 }
    pub fn AR(r: std::io::Result<u8>) -> u8 { std::mem::forget(r); 0 }
    pub fn AR3(r: std::thread::Result<u8>) -> u8 { std::mem::forget(r); 0 }
}
pub mod pm {
    mod er {
        pub enum ErP { A(crate::loud::Loud), B }
        pub enum ErN { AN(u32), B }
    }
    pub use self::er::{ErN, ErP};
    // THIS crate declares no type named `Result`: the payload spelling `Result<u8>` is std's io alias, imported by name
    mod er_io {
        use std::io::Result;
        pub enum ErR { AR(Result<u8>), B }
    }
    pub use self::er_io::ErR;
    // std's thread alias: `Result<T, Box<dyn Any + Send>>` — the boxed payload may own anything
    mod er_thr {
        use std::thread::Result;
        pub enum ErR3 { AR3(Result<u8>), B }
    }
    pub use self::er_thr::ErR3;
}
pub mod k3 {
    use crate::loud::Loud;
    use crate::other::{A, AN};
    // A4 — the lane's `std_matches` sees no competing `use`: the pattern tokens are skipped; the `S` claim must turn `M` in scan.rs
    pub fn a4_macro_use_dep_matches(mut v: Vec<Loud>) -> bool { use crate::pm::ErP::*; matches!(v.len(), A(v.pop().unwrap())) }
    // A4n — same under a glob of an enum PROVEN drop-free: depm's template builds `ErN::AN(3)`, which runs nothing
    pub fn a4n_macro_use_dep_matches_drop_free(v: Vec<u8>) -> bool { use crate::pm::ErN::*; matches!(v.len(), AN(3)) }
    pub fn c_a4_no_glob(mut v: Vec<Loud>) -> bool { matches!(v.len(), A(v.pop().unwrap())) }
    use crate::loud::LoudErr;
    use crate::other::{AR, AR3};
    use std::io::{Error, ErrorKind};
    // B1 — re-exported enum, payload `Result<u8>` = `std::io::Result<u8>`; the value built owns a LoudErr through io::Error's box
    pub fn b1_reexport_io_result_payload(mut v: Vec<LoudErr>) -> bool { use crate::pm::ErR::*; let _x = AR(Err(Error::new(ErrorKind::Other, v.pop().unwrap()))); false }
    pub fn c_b1_io_result_no_glob(mut v: Vec<LoudErr>) -> bool { let _x = AR(Err(Error::new(ErrorKind::Other, v.pop().unwrap()))); false }
    // B3 — payload `Result<u8>` = `std::thread::Result<u8>`; the Err arm is `Box<dyn Any + Send>` holding a Loud
    pub fn b3_reexport_thread_result_payload(mut v: Vec<Loud>) -> bool { use crate::pm::ErR3::*; let _x = AR3(Err(Box::new(v.pop().unwrap()))); false }
    pub fn c_b3_thread_result_no_glob(mut v: Vec<Loud>) -> bool { let _x = AR3(Err(Box::new(v.pop().unwrap()))); false }
}
