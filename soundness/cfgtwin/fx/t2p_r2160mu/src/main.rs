#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
#[macro_use] extern crate fxdep_t2p_npm;
#[derive(Debug)] #[my_attr] pub struct S3;
#[derive(Debug)] #[my_keep] pub struct Q3;
pub fn t2p_r2160_mu_e(v: S3) { let _ = &v; }
pub fn t2p_r2160_mu_q(v: Q3) { let _ = &v; }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_r2160_mu_e" => { let _ = t2p_r2160_mu_e(S3); }
        "t2p_r2160_mu_q" => { let _ = t2p_r2160_mu_q(Q3); }
        _ => panic!("unknown probe"),
    }
}
