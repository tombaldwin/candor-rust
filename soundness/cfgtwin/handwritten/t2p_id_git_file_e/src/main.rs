#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Ser { fn serialize(&self); }
#[derive(serde_derive::Serialize)] pub struct S;
pub fn t2p_id_git_file_e(s: &S) { s.serialize() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_id_git_file_e" => { let _ = t2p_id_git_file_e(&S); }
        _ => panic!("unknown probe"),
    }
}
