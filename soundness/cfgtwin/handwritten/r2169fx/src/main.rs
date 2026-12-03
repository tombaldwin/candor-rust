// R2169: drop glue through a return-position `impl Trait` and its neighbours. The effect is an explicit `Drop` that writes the marker.
// One variable per probe: HOW the value reaches its drop point. Each probe owns its drop type. `_q` twins drop a PURE Drop type.
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }

// control: the concrete type bound and dropped at scope end (the ordinary shape)
struct DCtl;
impl Drop for DCtl { fn drop(&mut self) { mark!(); } }
pub fn r2169_ctl_e() { let _x = DCtl; }

// (a) base: return-position impl Trait, bound with `let _x`
struct DA;
impl Drop for DA { fn drop(&mut self) { mark!(); } }
fn make_a() -> impl Sized { DA }
pub fn r2169_ret_e() { let _x = make_a(); }

// (a-q) the same with a PURE Drop
struct DAq;
impl Drop for DAq { fn drop(&mut self) { let _ = std::hint::black_box(1u8); } }
fn make_aq() -> impl Sized { DAq }
pub fn r2169_ret_q() { let _x = make_aq(); }

// (b) argument-position impl Trait: the callee drops its parameter
struct DB;
impl Drop for DB { fn drop(&mut self) { mark!(); } }
fn take_b(_v: impl Sized) {}
pub fn r2169_arg_e() { take_b(DB); }

// (c) Box<dyn Trait>
trait TrC {}
struct DC;
impl TrC for DC {}
impl Drop for DC { fn drop(&mut self) { mark!(); } }
fn make_c() -> Box<dyn TrC> { Box::new(DC) }
pub fn r2169_boxdyn_e() { let _x = make_c(); }

// (d) nested return: the outer impl-returning fn forwards an inner impl-returning fn
struct DD;
impl Drop for DD { fn drop(&mut self) { mark!(); } }
fn inner_d() -> impl Sized { DD }
fn outer_d() -> impl Sized { inner_d() }
pub fn r2169_nested_e() { let _x = outer_d(); }

// (d2) the impl value wrapped: returned inside a tuple / Option
struct DD2;
impl Drop for DD2 { fn drop(&mut self) { mark!(); } }
fn wrap_d2() -> (u8, impl Sized) { (1, DD2) }
pub fn r2169_tuple_e() { let _x = wrap_d2(); }

// (e) a temporary dropped at the end of its statement (never bound)
struct DE;
impl Drop for DE { fn drop(&mut self) { mark!(); } }
fn make_e() -> impl Sized { DE }
pub fn r2169_tmp_e() { make_e(); }

// (e2) `let _ = ...` drops at once
struct DE2;
impl Drop for DE2 { fn drop(&mut self) { mark!(); } }
fn make_e2() -> impl Sized { DE2 }
pub fn r2169_underscore_e() { let _ = make_e2(); }

// (f) impl Trait with a real trait bound, returned and dropped via a trait-method call on a temporary
trait TrF { fn id(&self) -> u8; }
struct DF;
impl TrF for DF { fn id(&self) -> u8 { 1 } }
impl Drop for DF { fn drop(&mut self) { mark!(); } }
fn make_f() -> impl TrF { DF }
pub fn r2169_bound_e() { let _n = make_f().id(); }

// (g) a TRAIT method returning `impl Sized` (return-position impl Trait in a trait), called on a concrete receiver
trait MkG { fn mk(&self) -> impl Sized; }
struct DG;
impl Drop for DG { fn drop(&mut self) { mark!(); } }
struct SG;
impl MkG for SG { fn mk(&self) -> impl Sized { DG } }
pub fn r2169_rpitit_e() { let _x = SG.mk(); }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "r2169_ctl_e" => r2169_ctl_e(), "r2169_ret_e" => r2169_ret_e(), "r2169_ret_q" => r2169_ret_q(), "r2169_arg_e" => r2169_arg_e(),
        "r2169_boxdyn_e" => r2169_boxdyn_e(), "r2169_nested_e" => r2169_nested_e(), "r2169_tuple_e" => r2169_tuple_e(),
        "r2169_tmp_e" => r2169_tmp_e(), "r2169_underscore_e" => r2169_underscore_e(), "r2169_bound_e" => r2169_bound_e(),
        "r2169_rpitit_e" => r2169_rpitit_e(),
        _ => panic!(),
    }
}
