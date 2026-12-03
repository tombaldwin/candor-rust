// R2178: an `impl` written inside a block that ALSO declares an item (`use`, `fn`, `macro_rules!`, `struct`, `const`, `extern crate`,
// `type`, `mod`, a glob `use`), its method called from a probe elsewhere. One variable per probe: the KIND of the block's other item
// (and, for `_hdr`, where the impl's header names it). Each probe owns its trait and type. The marker write is the effect; `_q` twins
// have the same shape with a PURE body and must not read a concrete effect.
#![allow(unused)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
pub mod tmod {
    pub trait TrB { fn go(&self); }
    pub trait TrBq { fn go(&self); }
    pub trait TrB2 { fn go(&self); }
    pub trait TrM { fn go(&self); }
    pub trait TrP { fn go(&self); }
    pub trait TrPq { fn go(&self); }
    pub trait TrP3 { fn go(&self); }
    pub trait TrX { type E; fn go(&self) -> Result<(), Self::E>; }
}
pub mod g2mod { pub trait TrY { fn go(&self); } }
pub mod gmod { pub fn gwrite() { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } }
use tmod::{TrB, TrBq, TrB2, TrM, TrP, TrPq, TrX};

// (use) a body-local `use` the impl's BODY names
trait TrA { fn go(&self); }
struct HA;
fn host_a() { use std::fs as afs; impl TrA for HA { fn go(&self) { afs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } } }
pub fn r2178_use_e() { HA.go(); }

// (use, q) the same with a pure body
trait TrAq { fn go(&self); }
struct HAq;
fn host_aq() { use std::hint as ahint; impl TrAq for HAq { fn go(&self) { let _ = ahint::black_box(1u8); } } }
pub fn r2178_use_q() { HAq.go(); }

// (use_hdr) the rkyv shape: `const _` whose `use` names the impl's TRAIT (the header)
struct HB;
const _: () = { use crate::tmod::TrB; impl TrB for HB { fn go(&self) { mark!(); } } };
pub fn r2178_usehdr_e() { HB.go(); }

// (use_hdr, q) the same with a pure body
struct HBq;
const _: () = { use crate::tmod::TrBq; impl TrBq for HBq { fn go(&self) { let _ = std::hint::black_box(2u8); } } };
pub fn r2178_usehdr_q() { HBq.go(); }

// (use_hdr renamed) the trait imported under another name
struct HB2;
const _: () = { use crate::tmod::TrB2 as Other; impl Other for HB2 { fn go(&self) { mark!(); } } };
pub fn r2178_userename_e() { HB2.go(); }

// (fn) a body-local `fn` the impl's body calls
trait TrC { fn go(&self); }
struct HC;
fn host_c() { fn helper_c() { mark!(); } impl TrC for HC { fn go(&self) { helper_c(); } } }
pub fn r2178_fn_e() { HC.go(); }

// (fn, q) an EFFECTFUL body-local fn the impl does NOT name beside a pure one it does: the copy must not be charged by containment
trait TrCq { fn go(&self); }
struct HCq;
fn host_cq() { fn noisy_cq() { mark!(); } fn quiet_cq() { let _ = std::hint::black_box(3u8); } impl TrCq for HCq { fn go(&self) { quiet_cq(); } } }
pub fn r2178_fn_q() { HCq.go(); }

// (macro_rules) a body-local macro the impl's body invokes
trait TrD { fn go(&self); }
struct HD;
fn host_d() { macro_rules! md { () => { mark!() }; } impl TrD for HD { fn go(&self) { md!(); } } }
pub fn r2178_macro_e() { HD.go(); }

// (struct) an unrelated body-local struct; the effect is in the impl's own body
trait TrE { fn go(&self); }
struct HE;
fn host_e() { struct Unrel; impl TrE for HE { fn go(&self) { mark!(); } } }
pub fn r2178_struct_e() { HE.go(); }

// (const) a body-local `const` the body names
trait TrF { fn go(&self); }
struct HF;
const _: () = { const BYTES: &[u8] = b"x"; impl TrF for HF { fn go(&self) { std::fs::write(std::env::var("MARK").unwrap(), BYTES).unwrap(); } } };
pub fn r2178_const_e() { HF.go(); }

// (extern crate) a body-local `extern crate .. as ..` the body names
trait TrG { fn go(&self); }
struct HG;
fn host_g() { extern crate std as gstd; impl TrG for HG { fn go(&self) { gstd::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } } }
pub fn r2178_extern_e() { HG.go(); }

// (local type's impl) the body calls a method of a body-local type, whose own impl does the write
trait TrH { fn go(&self); }
struct HH;
fn host_h() { struct WH; impl WH { fn w(&self) { mark!(); } } impl TrH for HH { fn go(&self) { WH.w(); } } }
pub fn r2178_localty_e() { HH.go(); }

// (method host) a `use` in a METHOD body
trait TrI { fn go(&self); }
struct HI;
struct OwnerI;
impl OwnerI { fn host(&self) { use std::fs as ifs; impl TrI for HI { fn go(&self) { ifs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } } } }
pub fn r2178_method_e() { HI.go(); }

// (nested) the `use` is in the OUTER block, the impl in an inner block that declares nothing
trait TrJ { fn go(&self); }
struct HJ;
fn host_j() { use std::fs as jfs; { impl TrJ for HJ { fn go(&self) { jfs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } } } }
pub fn r2178_nested_e() { HJ.go(); }

// (use in a generic header) a `use` the impl's generics / signature name
trait TrK { fn go(&self); }
struct WK<T>(std::marker::PhantomData<T>);
const _: () = { use std::marker::PhantomData as PD; impl<T> TrK for WK<T> where PD<T>: Sized { fn go(&self) { mark!(); } } };
pub fn r2178_generic_e() { WK::<u8>(std::marker::PhantomData).go(); }

// (inherent) an inherent impl in a block with a `use`
struct HL;
fn host_l() { use std::fs as lfs; impl HL { pub fn go_l(&self) { lfs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } } }
pub fn r2178_inherent_e() { HL.go_l(); }

// (ufcs) `<T as Tr>::m` over a header-`use` trait
struct HM;
const _: () = { use crate::tmod::TrM; impl TrM for HM { fn go(&self) { mark!(); } } };
pub fn r2178_ufcs_e() { <HM as TrM>::go(&HM); }

// (vacuity) an effectful in-block impl for one type beside a PURE module-level impl for another; the probe calls the pure one
trait TrV { fn go(&self); }
struct HV;
struct HV2;
fn host_v() { use std::fs as vfs; impl TrV for HV { fn go(&self) { vfs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } } }
impl TrV for HV2 { fn go(&self) { let _ = std::hint::black_box(4u8); } }
pub fn r2178_vac_q() { HV2.go(); }

// (alias) the impl's SELF TYPE is a body-local `type` alias of a module-level type
trait TrO { fn go(&self); }
struct HO;
fn host_o() { type AO = HO; impl TrO for AO { fn go(&self) { mark!(); } } }
pub fn r2178_alias_e() { HO.go(); }

// (glob) a body-local glob `use` the impl's TRAIT comes through
struct HP;
const _: () = { use crate::tmod::*; impl TrP for HP { fn go(&self) { mark!(); } } };
pub fn r2178_glob_e() { HP.go(); }

// (glob, q) the same with a pure body
struct HPq;
const _: () = { use crate::tmod::*; impl TrPq for HPq { fn go(&self) { let _ = std::hint::black_box(5u8); } } };
pub fn r2178_glob_q() { HPq.go(); }

// (mod) a body-local `mod`
trait TrR { fn go(&self); }
struct HR;
fn host_r() { mod rinner {} impl TrR for HR { fn go(&self) { mark!(); } } }
pub fn r2178_mod_e() { HR.go(); }

// (cfg) the block's `use` carries a `#[cfg]`
trait TrS { fn go(&self); }
struct HS;
fn host_s() { #[cfg(unix)] use std::fs as sfs; impl TrS for HS { fn go(&self) { sfs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } } }
pub fn r2178_cfg_e() { HS.go(); }

// (local self type, escaping as `dyn`) the self type is the block's own; a value leaves the block and is dispatched elsewhere
trait TrN { fn go(&self); }
fn mk_n() -> Box<dyn TrN> { struct LN; impl TrN for LN { fn go(&self) { mark!(); } } Box::new(LN) }
pub fn r2178_localdyn_e(b: Box<dyn TrN>) { b.go(); }

// (glob, body) a body-local glob `use` the impl's BODY names a fn through
trait TrP2 { fn go(&self); }
struct HP2;
fn host_p2() { use crate::gmod::*; impl TrP2 for HP2 { fn go(&self) { gwrite(); } } }
pub fn r2178_globbody_e() { HP2.go(); }

// (glob only) the block's glob is the ONLY thing that names the trait (the module does not import it)
struct HP3;
const _: () = { use crate::tmod::*; impl TrP3 for HP3 { fn go(&self) { mark!(); } } };
pub fn r2178_globonly_e() { use crate::tmod::TrP3 as _; HP3.go(); }

// (gate on) the impl sits in a `#[cfg(unix)]` block statement (the host is unix): the gate is carried and is on
trait TrT { fn go(&self); }
struct HT;
fn host_t() { #[cfg(unix)] { impl TrT for HT { fn go(&self) { mark!(); } } } }
pub fn r2178_gateon_e() { HT.go(); }

// (gate off, q) an EFFECTFUL impl in a `#[cfg(not(unix))]` block beside a PURE `#[cfg(unix)]` module-level impl: the gate must travel
trait TrT2 { fn go(&self); }
struct HT2;
fn host_t2() { #[cfg(not(unix))] { impl TrT2 for HT2 { fn go(&self) { mark!(); } } } }
#[cfg(unix)]
impl TrT2 for HT2 { fn go(&self) { let _ = std::hint::black_box(6u8); } }
pub fn r2178_gateoff_q() { HT2.go(); }

// (gate off, module-level control) the same twin pair written at module level: the family reads both cfg arms (the union), so this
// control fixes what `r2178_gateoff_q` may read — the body-local spelling must read exactly as its module-level twin does
trait TrT3 { fn go(&self); }
struct HT3;
#[cfg(not(unix))]
impl TrT3 for HT3 { fn go(&self) { mark!(); } }
#[cfg(unix)]
impl TrT3 for HT3 { fn go(&self) { let _ = std::hint::black_box(7u8); } }
pub fn r2178_gatemod_q() { HT3.go(); }

// (cfg sibling) a `#[cfg]` on ANOTHER item in the block (rkyv's `#[cfg(feature = "std")] impl Error for ..`)
trait TrU { fn go(&self); }
struct HU;
struct OtherU;
const _: () = { #[cfg(unix)] impl Clone for OtherU { fn clone(&self) -> Self { OtherU } } impl TrU for HU { fn go(&self) { mark!(); } } };
pub fn r2178_cfgsib_e() { HU.go(); }

// (cfg_attr doc host) the host carries `#[cfg_attr(.., doc(..))]` only
trait TrW { fn go(&self); }
struct HW;
#[cfg_attr(docsrs, doc(hidden))]
fn host_w() { use std::fs as wfs; impl TrW for HW { fn go(&self) { wfs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } } }
pub fn r2178_cfgattrdoc_e() { HW.go(); }

// (rkyv) the whole shape: a gated `const _`, `use` of the trait, a body-local error type with its own impls (one gated), the
// impl's associated type naming it
struct HX;
#[cfg(unix)]
const _: () = {
    use crate::tmod::TrX;
    use core::fmt;
    #[derive(Debug)]
    pub struct ErrX;
    impl fmt::Display for ErrX { fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "e") } }
    #[cfg(unix)]
    impl std::error::Error for ErrX {}
    impl TrX for HX { type E = ErrX; fn go(&self) -> Result<(), ErrX> { mark!(); Err(ErrX) } }
};
pub fn r2178_rkyv_e() { let _ = HX.go(); }

// (local self type, generic dispatch) the block's own type reaches a generic fn through a value made by the host
trait TrN2 { fn go(&self); }
fn mk_n2() -> impl TrN2 { struct LN2; impl TrN2 for LN2 { fn go(&self) { mark!(); } } LN2 }
pub fn r2178_localgen_e<T: TrN2>(t: T) { t.go(); }

// (two globs) two block globs that could each answer the trait: one copy per candidate, the real one keys the real trait
struct HY;
const _: () = { use crate::g2mod::*; use crate::gmod::*; impl TrY for HY { fn go(&self) { mark!(); } } };
pub fn r2178_glob2_e() { use crate::g2mod::TrY as _; HY.go(); }

// (cfg_attr carrying a cfg) the statement that holds the impl is gated through `#[cfg_attr(p, cfg(q))]` on the statement that holds the impl
trait TrZ { fn go(&self); }
struct HZ;
fn host_z() { #[cfg_attr(not(unix), cfg(any()))] { impl TrZ for HZ { fn go(&self) { mark!(); } } } }
pub fn r2178_cfgattr_e() { HZ.go(); }

// (cfg on a host parameter) a gate that gates nothing the walk copies
trait TrQ2 { fn go(&self); }
struct HQ2;
fn host_q2(#[cfg(unix)] _p: u8) { impl TrQ2 for HQ2 { fn go(&self) { mark!(); } } }
pub fn r2178_cfgparam_e() { HQ2.go(); }

// (R2183) a `#[cfg_attr]` whose payload is neither built-in nor a `cfg` (an attribute macro could rewrite what it decorates) on
// the nested fn that holds the impl: the attribute travels onto the copy; its `_q` twin is pure under the same attribute
trait TrM2 { fn go(&self); }
struct HM2;
fn host_m2() { #[cfg_attr(any(), ignore)] fn inner_m2() { impl TrM2 for HM2 { fn go(&self) { mark!(); } } } inner_m2(); }
pub fn r2178_cfgattrmac_e() { HM2.go(); }
trait TrM2q { fn go(&self); }
struct HM2q;
fn host_m2q() { #[cfg_attr(any(), ignore)] fn inner_m2q() { impl TrM2q for HM2q { fn go(&self) { let _ = std::hint::black_box(4u8); } } } inner_m2q(); }
pub fn r2178_cfgattrmac_q() { HM2q.go(); }

fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "r2178_use_e" => r2178_use_e(), "r2178_use_q" => r2178_use_q(), "r2178_usehdr_e" => r2178_usehdr_e(),
        "r2178_usehdr_q" => r2178_usehdr_q(), "r2178_userename_e" => r2178_userename_e(), "r2178_fn_e" => r2178_fn_e(),
        "r2178_fn_q" => r2178_fn_q(), "r2178_macro_e" => r2178_macro_e(), "r2178_struct_e" => r2178_struct_e(),
        "r2178_const_e" => r2178_const_e(), "r2178_extern_e" => r2178_extern_e(), "r2178_localty_e" => r2178_localty_e(),
        "r2178_method_e" => r2178_method_e(), "r2178_nested_e" => r2178_nested_e(), "r2178_generic_e" => r2178_generic_e(),
        "r2178_inherent_e" => r2178_inherent_e(), "r2178_ufcs_e" => r2178_ufcs_e(), "r2178_vac_q" => r2178_vac_q(),
        "r2178_alias_e" => r2178_alias_e(), "r2178_glob_e" => r2178_glob_e(), "r2178_glob_q" => r2178_glob_q(),
        "r2178_mod_e" => r2178_mod_e(), "r2178_cfg_e" => r2178_cfg_e(), "r2178_localdyn_e" => r2178_localdyn_e(mk_n()),
        "r2178_globbody_e" => r2178_globbody_e(), "r2178_globonly_e" => r2178_globonly_e(), "r2178_gateon_e" => r2178_gateon_e(),
        "r2178_gateoff_q" => r2178_gateoff_q(), "r2178_gatemod_q" => r2178_gatemod_q(), "r2178_cfgsib_e" => r2178_cfgsib_e(), "r2178_cfgattrdoc_e" => r2178_cfgattrdoc_e(),
        "r2178_rkyv_e" => r2178_rkyv_e(), "r2178_glob2_e" => r2178_glob2_e(), "r2178_cfgattr_e" => r2178_cfgattr_e(),
        "r2178_cfgparam_e" => r2178_cfgparam_e(), "r2178_cfgattrmac_e" => r2178_cfgattrmac_e(), "r2178_cfgattrmac_q" => r2178_cfgattrmac_q(), "r2178_localgen_e" => r2178_localgen_e(mk_n2()),
        _ => panic!(),
    }
    let _ = (host_a as fn(), host_aq as fn(), host_c as fn(), host_cq as fn(), host_d as fn(), host_e as fn(), host_g as fn(),
             host_h as fn(), host_j as fn(), host_l as fn(), host_v as fn(), host_o as fn(), host_r as fn(), host_s as fn(),
             host_p2 as fn(), host_t as fn(), host_t2 as fn(), host_w as fn(), host_z as fn(), host_q2 as fn(u8), host_m2 as fn(), host_m2q as fn());
}
