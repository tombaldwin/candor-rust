#![allow(unused, dead_code, non_camel_case_types)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
use std::fmt::{self, Display, Debug};
use std::error::Error;
#[derive(Debug)] struct LoudErr2189;
impl Display for LoudErr2189 { fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { mark!(); write!(f, "e") } }
impl Error for LoudErr2189 {}
pub fn r2189_refdyndisp_ctl(d: &dyn Display) { let _ = format!("{d}"); }
pub fn r2189_boxdyndisp_ctl(d: Box<dyn Display>) { let _ = format!("{d}"); }
pub fn r2189_boxdyntostr_e(d: Box<dyn Display>) { let _ = d.to_string(); }
pub fn r2189_refdynerr_e(e: &dyn Error) { let _ = format!("{e}"); }
pub fn r2189_boxdynerr_e(e: Box<dyn Error>) { let _ = format!("{e}"); }
pub fn r2189_boxdynerrss_e(e: Box<dyn Error + Send + Sync>) { let _ = format!("{}", e); }
pub fn r2189_boxdynerrtostr_e(e: Box<dyn Error>) { let _ = e.to_string(); }
pub fn r2189_generr_e<T: Error>(e: T) { let _ = format!("{e}"); }
pub fn r2189_reserr_e(r: Result<(), Box<dyn Error>>) { if let Err(e) = r { let _ = format!("{e}"); } }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "r2189_refdyndisp_ctl" => { r2189_refdyndisp_ctl(&LoudErr2189); }
        "r2189_boxdyndisp_ctl" => { r2189_boxdyndisp_ctl(Box::new(LoudErr2189)); }
        "r2189_boxdyntostr_e" => { r2189_boxdyntostr_e(Box::new(LoudErr2189)); }
        "r2189_refdynerr_e" => { r2189_refdynerr_e(&LoudErr2189); }
        "r2189_boxdynerr_e" => { r2189_boxdynerr_e(Box::new(LoudErr2189)); }
        "r2189_boxdynerrss_e" => { r2189_boxdynerrss_e(Box::new(LoudErr2189)); }
        "r2189_boxdynerrtostr_e" => { r2189_boxdynerrtostr_e(Box::new(LoudErr2189)); }
        "r2189_generr_e" => { r2189_generr_e(LoudErr2189); }
        "r2189_reserr_e" => { r2189_reserr_e(Err(Box::new(LoudErr2189))); }
        _ => panic!(),
    }
}
