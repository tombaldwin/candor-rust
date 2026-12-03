#![allow(unused, dead_code, non_camel_case_types)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
pub fn r2190n_iterator_q<I: Iterator<Item = u8>>(i: I) { for _ in i {} }
pub fn r2190n_iterdyn_q(i: Box<dyn Iterator<Item = u8>>) { let _: Vec<u8> = i.collect(); }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "r2190n_iterator_q" => { r2190n_iterator_q(vec![1u8].into_iter()); }
        "r2190n_iterdyn_q" => { r2190n_iterdyn_q(Box::new(vec![1u8].into_iter())); }
        _ => panic!(),
    }
}
