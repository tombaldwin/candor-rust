#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Shout { fn shout(&self); }
pub struct B;
pub struct PB; impl Shout for PB { fn shout(&self) {} }
pub trait At { fn at(&self); }
pub fn t2p_nwsh_body_e(b: &B) {
    mod async_trait { pub use fxdep_t2p_ident3::*; }
    struct A;
    #[async_trait::async_trait] impl At for A { fn at(&self) {} }
    b.shout()
}

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_nwsh_body_e" => { let _ = t2p_nwsh_body_e(&B); }
        _ => panic!("unknown probe"),
    }
}
