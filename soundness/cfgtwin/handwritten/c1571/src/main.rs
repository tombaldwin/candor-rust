#![allow(dead_code, unused_imports, clippy::all)]
pub fn r1571_e() { let db = fxdep_c1571::Db::connect(); match &db.inner { fxdep_c1571::ConnType::Shared(c) => c.ping(), fxdep_c1571::ConnType::None => {} } }
pub fn r1571_q() { let db = fxdep_c1571::Db::connect(); match &db.inner { fxdep_c1571::ConnType::Shared(c) => c.calm(), fxdep_c1571::ConnType::None => {} } }
fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "r1571_e" => r1571_e(),
        "r1571_q" => r1571_q(),
        _ => panic!(),
    }
}
