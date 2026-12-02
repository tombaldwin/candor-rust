#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
extern crate fxdep_t2p_ident3 as async_trait;
pub trait Shout { fn shout(&self); }
pub struct B;
pub struct PB; impl Shout for PB { fn shout(&self) {} }
pub trait At { fn at(&self); }
mod sub;
pub fn t2p_nwsh_xalias_e(b: &B) { b.shout() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_nwsh_xalias_e" => { let _ = t2p_nwsh_xalias_e(&B); }
        _ => panic!("unknown probe"),
    }
}
