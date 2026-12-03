#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Mk { fn mk(&self); }
pub struct HF; pub struct HC; pub struct HI; pub struct HJ; pub struct HQ;

#[fxdep_t2p_npm::strip_all_drop] pub mod em { #[derive(Clone, Copy)] pub struct EncS; }
#[fxdep_t2p_npm::strip_all_drop] pub mod en { pub struct EncN; }
#[fxdep_t2p_npm::strip_all_drop] pub mod eo { pub mod inner { #[derive(Clone, Copy)] pub struct EncD; } }
#[cfg_attr(all(), fxdep_t2p_npm::strip_all_drop)] pub mod ec { #[derive(Clone, Copy)] pub struct EncC; }
#[fxdep_t2p_npm::strip_all_quiet] pub mod eq { #[derive(Clone, Copy)] pub struct EncQ; }
pub mod ev { #[derive(Clone, Copy)] pub struct EncV; }
#[fxdep_t2p_npm::strip_all_drop] pub fn enc_fn_host() { #[derive(Clone, Copy)] struct EncF; impl crate::Mk for crate::HF { fn mk(&self) { let _s = EncF; } } }
#[fxdep_t2p_npm::strip_all_quiet] pub fn enc_fn_host_q() { #[derive(Clone, Copy)] struct EncFq; impl crate::Mk for crate::HQ { fn mk(&self) { let _s = EncFq; } } }
#[fxdep_t2p_npm::strip_all_drop] const _: () = { #[derive(Clone, Copy)] struct EncK; impl crate::Mk for crate::HC { fn mk(&self) { let _s = EncK; } } };
#[fxdep_t2p_npm::strip_all_drop] impl HI { pub fn hi(&self) { #[derive(Clone, Copy)] struct EncI; impl crate::Mk for crate::HJ { fn mk(&self) { let _s = EncI; } } } }
pub fn t2p_enc_mod_e(v: em::EncS) { let _ = &v; }
pub fn t2p_enc_mod_nc_e(v: en::EncN) { let _ = &v; }
pub fn t2p_enc_nest_e(v: eo::inner::EncD) { let _ = &v; }
pub fn t2p_enc_cfga_e(v: ec::EncC) { let _ = &v; }
pub fn t2p_enc_mod_q(v: eq::EncQ) { let _ = &v; }
pub fn t2p_enc_noattr_ctl(v: ev::EncV) { let _ = &v; }
pub fn t2p_enc_fn_e() { HF.mk() }
pub fn t2p_enc_fn_q() { HQ.mk() }
pub fn t2p_enc_const_e() { HC.mk() }
pub fn t2p_enc_impl_e() { HJ.mk() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_enc_mod_e" => { let _ = t2p_enc_mod_e(em::EncS); }
        "t2p_enc_mod_nc_e" => { let _ = t2p_enc_mod_nc_e(en::EncN); }
        "t2p_enc_nest_e" => { let _ = t2p_enc_nest_e(eo::inner::EncD); }
        "t2p_enc_cfga_e" => { let _ = t2p_enc_cfga_e(ec::EncC); }
        "t2p_enc_mod_q" => { let _ = t2p_enc_mod_q(eq::EncQ); }
        "t2p_enc_noattr_ctl" => { let _ = t2p_enc_noattr_ctl(ev::EncV); }
        "t2p_enc_fn_e" => { let _ = t2p_enc_fn_e(); }
        "t2p_enc_fn_q" => { let _ = t2p_enc_fn_q(); }
        "t2p_enc_const_e" => { let _ = t2p_enc_const_e(); }
        "t2p_enc_impl_e" => { let _ = t2p_enc_impl_e(); }
        _ => panic!("unknown probe"),
    }
}
