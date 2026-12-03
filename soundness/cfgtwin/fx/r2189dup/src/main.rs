#![allow(unused, dead_code, non_camel_case_types)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
fn mk2189d_err() -> Box<dyn std::error::Error> {
    #[derive(Debug)] struct E;
    impl std::fmt::Display for E { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { mark!(); write!(f, "e") } }
    impl std::error::Error for E {}
    Box::new(E)
}
pub fn r2189d_errorfmt_e(e: Box<dyn std::error::Error>) { let _ = format!("{e}"); }
fn mk2189d_disp() -> Box<dyn std::fmt::Display> { struct D; impl std::fmt::Display for D { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { mark!(); write!(f, "d") } } Box::new(D) }
pub fn r2189d_display_e(d: Box<dyn std::fmt::Display>) { let _ = d.to_string(); }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "r2189d_errorfmt_e" => { r2189d_errorfmt_e(mk2189d_err()); }
        "r2189d_display_e" => { r2189d_display_e(mk2189d_disp()); }
        _ => panic!(),
    }
}
