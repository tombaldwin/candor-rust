use fxdep_c1764::*;
pub struct T5; pub struct T6;
impl Tr for T5 {}
impl TrQ for T6 {}
pub mod child {
    use super::*;
    pub fn go_super_glob() { T5::m() }
    pub fn go_super_globq() { T6::mq() }
}
pub fn r1764_e() { child::go_super_glob() }
pub fn r1764_q() { child::go_super_globq() }
pub fn r1764b_e() { T5::m() }
pub fn r1764b_q() { T6::mq() }
pub mod expl { use fxdep_c1764::Tr; pub struct T7; impl Tr for T7 {} pub fn go() { T7::m() } }
pub fn r1764c_e() { expl::go() }
fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "r1764_e" => r1764_e(), "r1764_q" => r1764_q(),
        "r1764b_e" => r1764b_e(), "r1764c_e" => r1764c_e(), "r1764b_q" => r1764b_q(),
        _ => panic!(),
    }
}
