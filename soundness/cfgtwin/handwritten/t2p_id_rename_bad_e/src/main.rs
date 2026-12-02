#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Ser { fn serialize(&self); }
pub struct S;
#[async_trait::async_trait] impl Ser for S { fn serialize(&self) {} }
pub fn t2p_id_rename_bad_e(s: &S) { s.serialize() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_id_rename_bad_e" => { let _ = t2p_id_rename_bad_e(&S); }
        _ => panic!("unknown probe"),
    }
}
