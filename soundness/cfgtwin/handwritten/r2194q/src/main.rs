#![allow(unused, dead_code, non_camel_case_types)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
use std::fmt::{self, Display, Debug};
use std::error::Error;
#[derive(Debug)] pub struct QuietErr2194;
impl Display for QuietErr2194 { fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "e") } }
impl Error for QuietErr2194 {}
pub fn r2194q_iflet_fmt_q(r: Result<(), Box<dyn Error>>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194q_iflet_pos_q(r: Result<(), Box<dyn Error>>) { if let Err(e) = r { let _ = format!("{}", e); } }
pub fn r2194q_iflet_tostr_q(r: Result<(), Box<dyn Error>>) { if let Err(e) = r { let _ = e.to_string(); } }
pub fn r2194q_iflet_ss_q(r: Result<(), Box<dyn Error + Send + Sync>>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194q_iflet_else_q(r: Result<(), Box<dyn Error>>) { if let Err(e) = r { let _ = format!("{e}"); } else { } }
pub fn r2194q_match_fmt_q(r: Result<(), Box<dyn Error>>) { match r { Err(e) => { let _ = format!("{e}"); } Ok(_) => {} } }
pub fn r2194q_match_ref_q(r: &Result<(), Box<dyn Error>>) { match r { Err(e) => { let _ = format!("{e}"); } Ok(_) => {} } }
pub fn r2194q_match_guard_q(r: Result<(), Box<dyn Error>>) { match r { Err(e) if true => { let _ = format!("{e}"); } _ => {} } }
pub fn r2194q_whilelet_q(r: Result<(), Box<dyn Error>>) { while let Err(e) = r { let _ = format!("{e}"); break; } }
pub fn r2194q_letelse_q(r: Result<(), Box<dyn Error>>) { let Err(e) = r else { return; }; let _ = format!("{e}"); }
pub fn r2194q_unwrap_err_let_q(r: Result<(), Box<dyn Error>>) { let e = r.unwrap_err(); let _ = format!("{e}"); }
pub fn r2194q_expect_err_let_q(r: Result<(), Box<dyn Error>>) { let e = r.expect_err("x"); let _ = format!("{e}"); }
pub fn r2194q_unwrap_err_direct_q(r: Result<(), Box<dyn Error>>) { let _ = format!("{}", r.unwrap_err()); }
pub fn r2194q_err_some_q(r: Result<(), Box<dyn Error>>) { if let Some(e) = r.err() { let _ = format!("{e}"); } }
pub fn r2194q_err_match_q(r: Result<(), Box<dyn Error>>) { match r.err() { Some(e) => { let _ = format!("{e}"); } None => {} } }
pub fn r2194q_maperr_fmt_q(r: Result<(), Box<dyn Error>>) { let _ = r.map_err(|e| format!("{e}")); }
pub fn r2194q_maperr_tostr_q(r: Result<(), Box<dyn Error>>) { let _ = r.map_err(|e| e.to_string()); }
pub fn r2194q_or_else_q(r: Result<(), Box<dyn Error>>) { let _ = r.or_else(|e| { let _ = format!("{e}"); Ok::<(), ()>(()) }); }
pub fn r2194q_inspect_err_q(r: Result<(), Box<dyn Error>>) { let _ = r.inspect_err(|e| { let _ = format!("{e}"); }); }
pub fn r2194q_unwrap_or_else_q(r: Result<u8, Box<dyn Error>>) { let _ = r.unwrap_or_else(|e| { let _ = format!("{e}"); 0 }); }
pub fn r2194q_map_or_else_q(r: Result<u8, Box<dyn Error>>) { let _ = r.map_or_else(|e| format!("{e}"), |v| v.to_string()); }
pub fn r2194q_map_unwrap_or_else_q(r: Result<(), Box<dyn Error>>) { let _ = r.map(|_| String::new()).unwrap_or_else(|e| format!("{e}")); }
pub fn r2194q_annot_let_q() { let r: Result<(), Box<dyn Error>> = Err(Box::new(QuietErr2194)); if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194q_gen_err_q<T: Error>(r: Result<(), T>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194q_gen_disp_q<E: Display>(r: Result<(), E>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194q_impl_err_q(r: Result<(), impl Error>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194q_dispbox_q(r: Result<(), Box<dyn Display>>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194q_refdyn_q(r: Result<(), &dyn Error>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194q_concrete_q(r: Result<(), QuietErr2194>) { if let Err(e) = r { let _ = format!("{e}"); } }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "r2194q_iflet_fmt_q" => { r2194q_iflet_fmt_q(Err(Box::new(QuietErr2194))); }
        "r2194q_iflet_pos_q" => { r2194q_iflet_pos_q(Err(Box::new(QuietErr2194))); }
        "r2194q_iflet_tostr_q" => { r2194q_iflet_tostr_q(Err(Box::new(QuietErr2194))); }
        "r2194q_iflet_ss_q" => { r2194q_iflet_ss_q(Err(Box::new(QuietErr2194))); }
        "r2194q_iflet_else_q" => { r2194q_iflet_else_q(Err(Box::new(QuietErr2194))); }
        "r2194q_match_fmt_q" => { r2194q_match_fmt_q(Err(Box::new(QuietErr2194))); }
        "r2194q_match_ref_q" => { r2194q_match_ref_q(&Err(Box::new(QuietErr2194))); }
        "r2194q_match_guard_q" => { r2194q_match_guard_q(Err(Box::new(QuietErr2194))); }
        "r2194q_whilelet_q" => { r2194q_whilelet_q(Err(Box::new(QuietErr2194))); }
        "r2194q_letelse_q" => { r2194q_letelse_q(Err(Box::new(QuietErr2194))); }
        "r2194q_unwrap_err_let_q" => { r2194q_unwrap_err_let_q(Err(Box::new(QuietErr2194))); }
        "r2194q_expect_err_let_q" => { r2194q_expect_err_let_q(Err(Box::new(QuietErr2194))); }
        "r2194q_unwrap_err_direct_q" => { r2194q_unwrap_err_direct_q(Err(Box::new(QuietErr2194))); }
        "r2194q_err_some_q" => { r2194q_err_some_q(Err(Box::new(QuietErr2194))); }
        "r2194q_err_match_q" => { r2194q_err_match_q(Err(Box::new(QuietErr2194))); }
        "r2194q_maperr_fmt_q" => { r2194q_maperr_fmt_q(Err(Box::new(QuietErr2194))); }
        "r2194q_maperr_tostr_q" => { r2194q_maperr_tostr_q(Err(Box::new(QuietErr2194))); }
        "r2194q_or_else_q" => { r2194q_or_else_q(Err(Box::new(QuietErr2194))); }
        "r2194q_inspect_err_q" => { r2194q_inspect_err_q(Err(Box::new(QuietErr2194))); }
        "r2194q_unwrap_or_else_q" => { r2194q_unwrap_or_else_q(Err(Box::new(QuietErr2194))); }
        "r2194q_map_or_else_q" => { r2194q_map_or_else_q(Err(Box::new(QuietErr2194))); }
        "r2194q_map_unwrap_or_else_q" => { r2194q_map_unwrap_or_else_q(Err(Box::new(QuietErr2194))); }
        "r2194q_annot_let_q" => { r2194q_annot_let_q(); }
        "r2194q_gen_err_q" => { r2194q_gen_err_q(Err(QuietErr2194)); }
        "r2194q_gen_disp_q" => { r2194q_gen_disp_q(Err(QuietErr2194)); }
        "r2194q_impl_err_q" => { r2194q_impl_err_q(Err(QuietErr2194)); }
        "r2194q_dispbox_q" => { r2194q_dispbox_q(Err(Box::new(QuietErr2194))); }
        "r2194q_refdyn_q" => { r2194q_refdyn_q(Err(&QuietErr2194)); }
        "r2194q_concrete_q" => { r2194q_concrete_q(Err(QuietErr2194)); }
        _ => panic!(),
    }
}
