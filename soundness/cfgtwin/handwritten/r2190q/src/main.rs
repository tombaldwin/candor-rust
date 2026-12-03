#![allow(unused, dead_code, non_camel_case_types)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
struct QuietIt2190(u8);
impl Iterator for QuietIt2190 { type Item = u8; fn next(&mut self) -> Option<u8> { if self.0 == 0 { self.0 = 1; Some(1) } else { None } } }
fn mk2190q_iter() -> impl Iterator<Item = u8> { QuietIt2190(0) }
pub fn r2190q_iterhost_q() { for _ in mk2190q_iter() {} }
pub fn r2190q_iterator_q<I: Iterator<Item = u8>>(i: I) { for _ in i {} }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "r2190q_iterhost_q" => { r2190q_iterhost_q(); }
        "r2190q_iterator_q" => { r2190q_iterator_q(mk2190q_iter()); }
        _ => panic!(),
    }
}
