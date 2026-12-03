// R2168: an `impl LocalTrait for T` written INSIDE an item-scope BLOCK (a fn body, closure, const block, method body), the trait method
// called from a probe elsewhere. One variable per probe: the SPELLING of the enclosing block; each probe owns its trait and type.
// The marker write is the effect; `_q` twins have the same shape with a PURE body (must not read a concrete effect).
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }

// control: the impl at module level (the ordinary shape)
trait LtTop { fn go(&self); }
struct HTop;
impl LtTop for HTop { fn go(&self) { mark!(); } }
pub fn r2168_top_e() { HTop.go(); }

// (a) base: impl inside a fn body; the enclosing fn is never called
trait LtA { fn go(&self); }
struct HA;
fn host_a() { impl LtA for HA { fn go(&self) { mark!(); } } }
pub fn r2168_fnbody_e() { HA.go(); }

// (a-q) the same, PURE body
trait LtAq { fn go(&self); }
struct HAq;
fn host_aq() { impl LtAq for HAq { fn go(&self) { let _ = std::hint::black_box(1u8); } } }
pub fn r2168_fnbody_q() { HAq.go(); }

// (a2) the enclosing fn IS called from the probe (the effect is then reachable both ways)
trait LtA2 { fn go(&self); }
struct HA2;
fn host_a2() { impl LtA2 for HA2 { fn go(&self) { mark!(); } } }
pub fn r2168_fnbody_called_e() { host_a2(); HA2.go(); }

// (b) impl inside a closure body
trait LtB { fn go(&self); }
struct HB;
pub fn r2168_closure_e() {
    let _c = || { impl LtB for HB { fn go(&self) { mark!(); } } };
    HB.go();
}

// (c) impl inside a const block
trait LtC { fn go(&self); }
struct HC;
const _: () = { impl LtC for HC { fn go(&self) { mark!(); } } };
pub fn r2168_const_e() { HC.go(); }

// (c2) impl inside an inline const expression block in a fn
trait LtC2 { fn go(&self); }
struct HC2;
pub fn r2168_inlineconst_e() {
    let _v = const { { impl LtC2 for HC2 { fn go(&self) { mark!(); } } 1u8 } };
    HC2.go();
}

// (d) impl inside a METHOD body
trait LtD { fn go(&self); }
struct HD;
struct OwnerD;
impl OwnerD { fn host(&self) { impl LtD for HD { fn go(&self) { mark!(); } } } }
pub fn r2168_method_e() { HD.go(); }

// (e) a generic impl inside a fn body, called with a concrete instantiation
trait LtE { fn go(&self); }
trait MarkE {}
struct WE<T>(std::marker::PhantomData<T>);
struct ME;
impl MarkE for ME {}
fn host_e() { impl<T: MarkE> LtE for WE<T> { fn go(&self) { mark!(); } } }
pub fn r2168_generic_e() { WE::<ME>(std::marker::PhantomData).go(); }

// (f) UFCS call of an in-fn-body impl
trait LtF { fn go(&self); }
struct HF;
fn host_f() { impl LtF for HF { fn go(&self) { mark!(); } } }
pub fn r2168_ufcs_e() { <HF as LtF>::go(&HF); }

// (f2) UFCS through the trait path only (`LtF2::go(&x)`)
trait LtF2 { fn go(&self); }
struct HF2;
fn host_f2() { impl LtF2 for HF2 { fn go(&self) { mark!(); } } }
pub fn r2168_ufcs2_e() { LtF2::go(&HF2); }

// (g) the brief's own spelling: an associated constructor-style method `HF.mk()` on a unit struct, impl in a fn body
trait LtG { fn mk(&self); }
struct HG;
fn host_g() { impl LtG for HG { fn mk(&self) { mark!(); } } }
pub fn r2168_mk_e() { HG.mk(); }

// (h) VACUITY: an effectful in-body impl of the trait for ONE type beside a PURE module-level impl for ANOTHER; the probe calls the pure one
trait LtV { fn go(&self); }
struct HV;
struct HV2;
fn host_v() { impl LtV for HV { fn go(&self) { mark!(); } } }
impl LtV for HV2 { fn go(&self) { let _ = std::hint::black_box(2u8); } }
pub fn r2168_vac_q() { HV2.go(); }

// (i) the host fn carries its own `#[cfg]`
trait LtI { fn go(&self); }
struct HI;
#[cfg(not(test))]
fn host_i() { impl LtI for HI { fn go(&self) { mark!(); } } }
pub fn r2168_cfghost_e() { HI.go(); }

// (j) the host body declares another item (a body-local `use`) the impl's body names
trait LtJ { fn go(&self); }
struct HJ;
fn host_j() { use std::fs as jfs; impl LtJ for HJ { fn go(&self) { jfs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } } }
pub fn r2168_blockuse_e() { HJ.go(); }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "r2168_top_e" => r2168_top_e(), "r2168_fnbody_e" => r2168_fnbody_e(), "r2168_fnbody_q" => r2168_fnbody_q(),
        "r2168_fnbody_called_e" => r2168_fnbody_called_e(), "r2168_closure_e" => r2168_closure_e(), "r2168_const_e" => r2168_const_e(),
        "r2168_inlineconst_e" => r2168_inlineconst_e(), "r2168_method_e" => r2168_method_e(), "r2168_generic_e" => r2168_generic_e(),
        "r2168_ufcs_e" => r2168_ufcs_e(), "r2168_ufcs2_e" => r2168_ufcs2_e(), "r2168_mk_e" => r2168_mk_e(),
        "r2168_vac_q" => r2168_vac_q(), "r2168_cfghost_e" => r2168_cfghost_e(), "r2168_blockuse_e" => r2168_blockuse_e(),
        _ => panic!(),
    }
    let _ = (host_a as fn(), host_aq as fn(), host_a2 as fn(), host_e as fn(), host_f as fn(), host_f2 as fn(), host_g as fn(), host_v as fn(), host_i as fn(), host_j as fn());
}
