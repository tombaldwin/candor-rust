#![allow(unused, dead_code, non_camel_case_types)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
use std::fmt::{self, Display, Debug};
use std::error::Error;
#[derive(Debug)] pub struct LoudErr2194;
impl Display for LoudErr2194 { fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { mark!(); write!(f, "e") } }
impl Error for LoudErr2194 {}
pub fn r2194fx_iflet_fmt_e(r: Result<(), Box<dyn Error>>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194fx_iflet_pos_e(r: Result<(), Box<dyn Error>>) { if let Err(e) = r { let _ = format!("{}", e); } }
pub fn r2194fx_iflet_tostr_e(r: Result<(), Box<dyn Error>>) { if let Err(e) = r { let _ = e.to_string(); } }
pub fn r2194fx_iflet_ss_e(r: Result<(), Box<dyn Error + Send + Sync>>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194fx_iflet_else_e(r: Result<(), Box<dyn Error>>) { if let Err(e) = r { let _ = format!("{e}"); } else { } }
pub fn r2194fx_match_fmt_e(r: Result<(), Box<dyn Error>>) { match r { Err(e) => { let _ = format!("{e}"); } Ok(_) => {} } }
pub fn r2194fx_match_ref_e(r: &Result<(), Box<dyn Error>>) { match r { Err(e) => { let _ = format!("{e}"); } Ok(_) => {} } }
pub fn r2194fx_match_guard_e(r: Result<(), Box<dyn Error>>) { match r { Err(e) if true => { let _ = format!("{e}"); } _ => {} } }
pub fn r2194fx_whilelet_e(r: Result<(), Box<dyn Error>>) { while let Err(e) = r { let _ = format!("{e}"); break; } }
pub fn r2194fx_letelse_e(r: Result<(), Box<dyn Error>>) { let Err(e) = r else { return; }; let _ = format!("{e}"); }
pub fn r2194fx_unwrap_err_let_e(r: Result<(), Box<dyn Error>>) { let e = r.unwrap_err(); let _ = format!("{e}"); }
pub fn r2194fx_expect_err_let_e(r: Result<(), Box<dyn Error>>) { let e = r.expect_err("x"); let _ = format!("{e}"); }
pub fn r2194fx_unwrap_err_direct_e(r: Result<(), Box<dyn Error>>) { let _ = format!("{}", r.unwrap_err()); }
pub fn r2194fx_err_some_e(r: Result<(), Box<dyn Error>>) { if let Some(e) = r.err() { let _ = format!("{e}"); } }
pub fn r2194fx_err_match_e(r: Result<(), Box<dyn Error>>) { match r.err() { Some(e) => { let _ = format!("{e}"); } None => {} } }
pub fn r2194fx_maperr_fmt_e(r: Result<(), Box<dyn Error>>) { let _ = r.map_err(|e| format!("{e}")); }
pub fn r2194fx_maperr_tostr_e(r: Result<(), Box<dyn Error>>) { let _ = r.map_err(|e| e.to_string()); }
pub fn r2194fx_or_else_e(r: Result<(), Box<dyn Error>>) { let _ = r.or_else(|e| { let _ = format!("{e}"); Ok::<(), ()>(()) }); }
pub fn r2194fx_inspect_err_e(r: Result<(), Box<dyn Error>>) { let _ = r.inspect_err(|e| { let _ = format!("{e}"); }); }
pub fn r2194fx_unwrap_or_else_e(r: Result<u8, Box<dyn Error>>) { let _ = r.unwrap_or_else(|e| { let _ = format!("{e}"); 0 }); }
pub fn r2194fx_map_or_else_e(r: Result<u8, Box<dyn Error>>) { let _ = r.map_or_else(|e| format!("{e}"), |v| v.to_string()); }
pub fn r2194fx_map_unwrap_or_else_e(r: Result<(), Box<dyn Error>>) { let _ = r.map(|_| String::new()).unwrap_or_else(|e| format!("{e}")); }
pub fn r2194fx_annot_let_e() { let r: Result<(), Box<dyn Error>> = Err(Box::new(LoudErr2194)); if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194fx_gen_err_e<T: Error>(r: Result<(), T>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194fx_gen_disp_e<E: Display>(r: Result<(), E>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194fx_impl_err_e(r: Result<(), impl Error>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194fx_dispbox_e(r: Result<(), Box<dyn Display>>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194fx_refdyn_e(r: Result<(), &dyn Error>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194fx_concrete_e(r: Result<(), LoudErr2194>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194fx_string_q(r: Result<(), String>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194fx_ioerr_q(r: Result<(), std::fmt::Error>) { if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194fx_unit_q(r: Result<(), ()>) { match r { Err(e) => { let _ = format!("{e:?}"); } Ok(_) => {} } }
pub fn r2194fx_maperr_string_q(r: Result<(), String>) { let _ = r.map_err(|e| e.to_string()); }
fn mk2194() -> Result<(), Box<dyn Error>> { Err(Box::new(LoudErr2194)) }
struct H2194 { r: Result<(), Box<dyn Error>> }
pub struct M2194; impl M2194 { pub fn mk() -> Result<(), Box<dyn Error>> { Err(Box::new(LoudErr2194)) } pub fn go(&self) -> Result<(), Box<dyn Error>> { Err(Box::new(LoudErr2194)) } }
fn mkimp2194() -> Result<(), impl Error> { Err(LoudErr2194) }
fn mkconc2194() -> Result<(), LoudErr2194> { Err(LoudErr2194) }
pub fn r2194fx_call_res_e() { if let Err(e) = mk2194() { let _ = format!("{e}"); } }
pub fn r2194fx_call_match_e() { match mk2194() { Err(e) => { let _ = format!("{e}"); } Ok(_) => {} } }
pub fn r2194fx_call_assoc_e() { if let Err(e) = M2194::mk() { let _ = format!("{e}"); } }
pub fn r2194fx_call_method_e(m: M2194) { if let Err(e) = m.go() { let _ = format!("{e}"); } }
pub fn r2194fx_call_unwrap_err_e() { let e = mk2194().unwrap_err(); let _ = format!("{e}"); }
pub fn r2194fx_call_maperr_e() { let _ = mk2194().map_err(|e| e.to_string()); }
pub fn r2194fx_call_imp_e() { if let Err(e) = mkimp2194() { let _ = format!("{e}"); } }
pub fn r2194fx_call_conc_e() { if let Err(e) = mkconc2194() { let _ = format!("{e}"); } }
pub fn r2194fx_let_call_e() { let r = mk2194(); if let Err(e) = r { let _ = format!("{e}"); } }
pub fn r2194fx_let_call_match_e() { let r = mk2194(); match r { Err(e) => { let _ = format!("{e}"); } Ok(_) => {} } }
pub fn r2194fx_field_res_e(h: H2194) { if let Err(e) = h.r { let _ = format!("{e}"); } }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "r2194fx_iflet_fmt_e" => { r2194fx_iflet_fmt_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_iflet_pos_e" => { r2194fx_iflet_pos_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_iflet_tostr_e" => { r2194fx_iflet_tostr_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_iflet_ss_e" => { r2194fx_iflet_ss_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_iflet_else_e" => { r2194fx_iflet_else_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_match_fmt_e" => { r2194fx_match_fmt_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_match_ref_e" => { r2194fx_match_ref_e(&Err(Box::new(LoudErr2194))); }
        "r2194fx_match_guard_e" => { r2194fx_match_guard_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_whilelet_e" => { r2194fx_whilelet_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_letelse_e" => { r2194fx_letelse_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_unwrap_err_let_e" => { r2194fx_unwrap_err_let_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_expect_err_let_e" => { r2194fx_expect_err_let_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_unwrap_err_direct_e" => { r2194fx_unwrap_err_direct_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_err_some_e" => { r2194fx_err_some_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_err_match_e" => { r2194fx_err_match_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_maperr_fmt_e" => { r2194fx_maperr_fmt_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_maperr_tostr_e" => { r2194fx_maperr_tostr_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_or_else_e" => { r2194fx_or_else_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_inspect_err_e" => { r2194fx_inspect_err_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_unwrap_or_else_e" => { r2194fx_unwrap_or_else_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_map_or_else_e" => { r2194fx_map_or_else_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_map_unwrap_or_else_e" => { r2194fx_map_unwrap_or_else_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_annot_let_e" => { r2194fx_annot_let_e(); }
        "r2194fx_gen_err_e" => { r2194fx_gen_err_e(Err(LoudErr2194)); }
        "r2194fx_gen_disp_e" => { r2194fx_gen_disp_e(Err(LoudErr2194)); }
        "r2194fx_impl_err_e" => { r2194fx_impl_err_e(Err(LoudErr2194)); }
        "r2194fx_dispbox_e" => { r2194fx_dispbox_e(Err(Box::new(LoudErr2194))); }
        "r2194fx_refdyn_e" => { r2194fx_refdyn_e(Err(&LoudErr2194)); }
        "r2194fx_concrete_e" => { r2194fx_concrete_e(Err(LoudErr2194)); }
        "r2194fx_string_q" => { r2194fx_string_q(Err(String::from("x"))); }
        "r2194fx_ioerr_q" => { r2194fx_ioerr_q(Err(std::fmt::Error)); }
        "r2194fx_unit_q" => { r2194fx_unit_q(Err(())); }
        "r2194fx_maperr_string_q" => { r2194fx_maperr_string_q(Err(String::from("x"))); }
        "r2194fx_call_res_e" => { r2194fx_call_res_e(); }
        "r2194fx_call_match_e" => { r2194fx_call_match_e(); }
        "r2194fx_call_assoc_e" => { r2194fx_call_assoc_e(); }
        "r2194fx_call_method_e" => { r2194fx_call_method_e(M2194); }
        "r2194fx_call_unwrap_err_e" => { r2194fx_call_unwrap_err_e(); }
        "r2194fx_call_maperr_e" => { r2194fx_call_maperr_e(); }
        "r2194fx_call_imp_e" => { r2194fx_call_imp_e(); }
        "r2194fx_call_conc_e" => { r2194fx_call_conc_e(); }
        "r2194fx_let_call_e" => { r2194fx_let_call_e(); }
        "r2194fx_let_call_match_e" => { r2194fx_let_call_match_e(); }
        "r2194fx_field_res_e" => { r2194fx_field_res_e(H2194 { r: Err(Box::new(LoudErr2194)) }); }
        _ => panic!(),
    }
}
