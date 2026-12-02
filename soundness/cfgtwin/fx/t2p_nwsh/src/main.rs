#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Shout { fn shout(&self); }
pub struct B;
pub struct PB; impl Shout for PB { fn shout(&self) {} }
pub trait At { fn at(&self); }
mod async_trait { pub use fxdep_t2p_ident3::async_trait; }
mod serde { pub use fxdep_t2p_ident3::Serialize; }
pub struct A; #[async_trait::async_trait] impl At for A { fn at(&self) {} }
#[derive(serde::Serialize)] pub struct T;
#[cfg_attr(not(feature = "off"), derive(serde::Serialize))] pub struct TC;
pub fn t2p_nwsh_mod_attr_e(b: &B) { b.shout() }
pub fn t2p_nwsh_mod_derive_e() { let _t = T; }
pub fn t2p_nwsh_mod_cfgattr_e() { let _t = TC; }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_nwsh_mod_attr_e" => { let _ = t2p_nwsh_mod_attr_e(&B); }
        "t2p_nwsh_mod_derive_e" => { let _ = t2p_nwsh_mod_derive_e(); }
        "t2p_nwsh_mod_cfgattr_e" => { let _ = t2p_nwsh_mod_cfgattr_e(); }
        _ => panic!("unknown probe"),
    }
}
