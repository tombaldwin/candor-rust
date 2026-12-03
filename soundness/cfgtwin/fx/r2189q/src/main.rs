#![allow(unused, dead_code, non_camel_case_types)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
use std::fmt::{self, Display};
use std::error::Error;
#[derive(Debug)] struct QuietErr2189;
impl Display for QuietErr2189 { fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "q") } }
impl Error for QuietErr2189 {}
pub fn r2189q_boxdynerr_q(e: Box<dyn Error>) { let _ = format!("{e}"); }
pub fn r2189q_generr_q<T: Error>(e: T) { let _ = format!("{e}"); }
pub fn r2189q_boxdyntostr_q(d: Box<dyn Display>) { let _ = d.to_string(); }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "r2189q_boxdynerr_q" => { r2189q_boxdynerr_q(Box::new(QuietErr2189)); }
        "r2189q_generr_q" => { r2189q_generr_q(QuietErr2189); }
        "r2189q_boxdyntostr_q" => { r2189q_boxdyntostr_q(Box::new(QuietErr2189)); }
        _ => panic!(),
    }
}
