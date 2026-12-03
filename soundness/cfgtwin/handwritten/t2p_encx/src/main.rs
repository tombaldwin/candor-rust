#![feature(proc_macro_hygiene, custom_inner_attributes)]
#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

#[fxdep_t2p_npm::strip_all_drop] pub mod eol;
#[path = "enc_other.rs"] #[fxdep_t2p_npm::strip_all_drop] pub mod epa;
pub mod ein { #![fxdep_t2p_npm::strip_all_drop] #[derive(Clone, Copy)] pub struct EncIn; }
pub mod efile;
pub mod efb;
mod eib { #![fxdep_t2p_pm::rewrite_mod] pub fn ib() {} }
pub fn t2p_encx_ool_ctl(v: eol::EncOl) { let _ = &v; }
pub fn t2p_encx_path_ctl(v: epa::EncPa) { let _ = &v; }
pub fn t2p_encx_inner_e(v: ein::EncIn) { let _ = &v; }
pub fn t2p_encx_file_e(v: efile::EncFi) { let _ = &v; }
pub fn t2p_encx_filebody_e() { efb::fb() }
pub fn t2p_encx_inbody_e() { eib::ib() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_encx_ool_ctl" => { let _ = t2p_encx_ool_ctl(eol::EncOl); }
        "t2p_encx_path_ctl" => { let _ = t2p_encx_path_ctl(epa::EncPa); }
        "t2p_encx_inner_e" => { let _ = t2p_encx_inner_e(ein::EncIn); }
        "t2p_encx_file_e" => { let _ = t2p_encx_file_e(efile::EncFi); }
        "t2p_encx_filebody_e" => { let _ = t2p_encx_filebody_e(); }
        "t2p_encx_inbody_e" => { let _ = t2p_encx_inbody_e(); }
        _ => panic!("unknown probe"),
    }
}
