#![allow(unused, dead_code, non_camel_case_types, clippy::all)]
pub static ARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[macro_export]
macro_rules! mark { () => { if $crate::ARMED.load(std::sync::atomic::Ordering::SeqCst) { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() } }; }
pub trait Tr { fn tag(&self) -> u8 { 0 } }
pub struct Quiet; impl Tr for Quiet {}

pub struct G;
impl Tr for G {}
impl Drop for G { fn drop(&mut self) { mark!(); } }
pub fn mk_named() -> G { G }
pub fn mk_impl() -> impl Tr { G }
pub fn mk_dyn() -> Box<dyn Tr> { Box::new(G) }
pub fn mk_dynsend() -> Box<dyn Tr + Send> { Box::new(G) }
pub fn mk_any() -> Box<dyn std::any::Any> { Box::new(G) }
pub struct H; impl Drop for H { fn drop(&mut self) { let _ = std::hint::black_box(9u8); } }

pub struct Holder { pub g: Box<dyn Tr> }
trait Other { fn o(&self) -> u8 { 0 } }
struct QuietO; impl Other for QuietO {}
static SLOT: std::sync::Mutex<Option<Box<dyn Tr + Send>>> = std::sync::Mutex::new(None);
pub fn p_named_drop(g: G) { drop(g); }
pub fn p_named_scope(g: G) {  }
pub fn p_named_letscope(g: G) { let _g = g; }
pub fn p_named_assign(s: &mut G, n: G) { *s = n; }
pub fn p_named_replace(s: &mut G, n: G) { let _ = std::mem::replace(s, n); }
pub fn p_named_takedisc(s: &mut Option<G>) { s.take(); }
pub fn p_named_takelocal(s: &mut Option<G>) { let _g = s.take(); }
pub fn p_named_setnone(s: &mut Option<G>) { *s = None; }
pub fn p_named_clear(v: &mut Vec<G>) { v.clear(); }
pub fn p_gen_drop<T: Tr>(g: T) { drop(g); }
pub fn p_gen_scope<T: Tr>(g: T) {  }
pub fn p_gen_letscope<T: Tr>(g: T) { let _g = g; }
pub fn p_gen_assign<T: Tr>(s: &mut T, n: T) { *s = n; }
pub fn p_gen_replace<T: Tr>(s: &mut T, n: T) { let _ = std::mem::replace(s, n); }
pub fn p_gen_takedisc<T: Tr>(s: &mut Option<T>) { s.take(); }
pub fn p_gen_takelocal<T: Tr>(s: &mut Option<T>) { let _g = s.take(); }
pub fn p_gen_setnone<T: Tr>(s: &mut Option<T>) { *s = None; }
pub fn p_gen_clear<T: Tr>(v: &mut Vec<T>) { v.clear(); }
pub fn p_dyn_drop(g: Box<dyn Tr>) { drop(g); }
pub fn p_dyn_scope(g: Box<dyn Tr>) {  }
pub fn p_dyn_letscope(g: Box<dyn Tr>) { let _g = g; }
pub fn p_dyn_assign(s: &mut Box<dyn Tr>, n: Box<dyn Tr>) { *s = n; }
pub fn p_dyn_replace(s: &mut Box<dyn Tr>, n: Box<dyn Tr>) { let _ = std::mem::replace(s, n); }
pub fn p_dyn_takedisc(s: &mut Option<Box<dyn Tr>>) { s.take(); }
pub fn p_dyn_takelocal(s: &mut Option<Box<dyn Tr>>) { let _g = s.take(); }
pub fn p_dyn_setnone(s: &mut Option<Box<dyn Tr>>) { *s = None; }
pub fn p_dyn_clear(v: &mut Vec<Box<dyn Tr>>) { v.clear(); }
pub fn p_impl_drop(g: impl Tr) { drop(g); }
pub fn p_impl_scope(g: impl Tr) {  }
pub fn p_impl_letscope(g: impl Tr) { let _g = g; }
pub fn p_impl_takedisc(s: &mut Option<impl Tr>) { s.take(); }
pub fn p_impl_takelocal(s: &mut Option<impl Tr>) { let _g = s.take(); }
pub fn p_impl_setnone(s: &mut Option<impl Tr>) { *s = None; }
pub fn p_impl_clear(v: &mut Vec<impl Tr>) { v.clear(); }
pub fn p_any_drop(g: Box<dyn std::any::Any>) { drop(g); }
pub fn p_any_scope(g: Box<dyn std::any::Any>) {  }
pub fn p_any_letscope(g: Box<dyn std::any::Any>) { let _g = g; }
pub fn p_any_assign(s: &mut Box<dyn std::any::Any>, n: Box<dyn std::any::Any>) { *s = n; }
pub fn p_any_replace(s: &mut Box<dyn std::any::Any>, n: Box<dyn std::any::Any>) { let _ = std::mem::replace(s, n); }
pub fn p_any_takedisc(s: &mut Option<Box<dyn std::any::Any>>) { s.take(); }
pub fn p_any_takelocal(s: &mut Option<Box<dyn std::any::Any>>) { let _g = s.take(); }
pub fn p_any_setnone(s: &mut Option<Box<dyn std::any::Any>>) { *s = None; }
pub fn p_any_clear(v: &mut Vec<Box<dyn std::any::Any>>) { v.clear(); }
pub fn p_arc_drop(g: std::sync::Arc<dyn Tr>) { drop(g); }
pub fn p_arc_scope(g: std::sync::Arc<dyn Tr>) {  }
pub fn p_arc_letscope(g: std::sync::Arc<dyn Tr>) { let _g = g; }
pub fn p_arc_assign(s: &mut std::sync::Arc<dyn Tr>, n: std::sync::Arc<dyn Tr>) { *s = n; }
pub fn p_arc_replace(s: &mut std::sync::Arc<dyn Tr>, n: std::sync::Arc<dyn Tr>) { let _ = std::mem::replace(s, n); }
pub fn p_arc_takedisc(s: &mut Option<std::sync::Arc<dyn Tr>>) { s.take(); }
pub fn p_arc_takelocal(s: &mut Option<std::sync::Arc<dyn Tr>>) { let _g = s.take(); }
pub fn p_arc_setnone(s: &mut Option<std::sync::Arc<dyn Tr>>) { *s = None; }
pub fn p_arc_clear(v: &mut Vec<std::sync::Arc<dyn Tr>>) { v.clear(); }
pub fn p_field_drop(g: Holder) { drop(g); }
pub fn p_field_scope(g: Holder) {  }
pub fn p_field_letscope(g: Holder) { let _g = g; }
pub fn p_field_assign(s: &mut Holder, n: Holder) { *s = n; }
pub fn p_field_replace(s: &mut Holder, n: Holder) { let _ = std::mem::replace(s, n); }
pub fn p_field_takedisc(s: &mut Option<Holder>) { s.take(); }
pub fn p_field_takelocal(s: &mut Option<Holder>) { let _g = s.take(); }
pub fn p_field_setnone(s: &mut Option<Holder>) { *s = None; }
pub fn p_field_clear(v: &mut Vec<Holder>) { v.clear(); }
pub fn p_rpit_drop() { let g = mk_impl(); drop(g); }
pub fn p_rpit_scope() { let _g = mk_impl(); }
pub fn p_rpit_temp() { mk_impl(); }
pub fn p_rpit_under() { let _ = mk_impl(); }
pub fn p_rpit_fwd() -> impl Tr { mk_impl() }
pub fn p_rdyn_drop() { let g = mk_dyn(); drop(g); }
pub fn p_rdyn_scope() { let _g = mk_dyn(); }
pub fn p_rdyn_temp() { mk_dyn(); }
pub fn p_rdyn_under() { let _ = mk_dyn(); }
pub fn p_rdyn_fwd() -> Box<dyn Tr> { mk_dyn() }
pub fn p_rnamed_drop() { let g = mk_named(); drop(g); }
pub fn p_rnamed_scope() { let _g = mk_named(); }
pub fn p_rnamed_temp() { mk_named(); }
pub fn p_rnamed_under() { let _ = mk_named(); }
pub fn p_rnamed_fwd() -> G { mk_named() }
pub fn p_slot_stlocal() { let _g = SLOT.lock().unwrap().take(); }
pub fn p_slot_stdrop() { let g = SLOT.lock().unwrap().take(); drop(g); }
pub fn p_slot_stdisc() { SLOT.lock().unwrap().take(); }
pub fn p_slot_stnone() { *SLOT.lock().unwrap() = None; }
pub fn c_u32_drop(x: u32) { drop(x); }
pub fn c_string_drop(s: String) { drop(s); }
pub fn c_other_drop(g: Box<dyn Other>) { drop(g); }
pub fn c_other_scope(g: Box<dyn Other>) { let _g = g; }
pub fn c_quiet_dyn_drop(g: Box<dyn Tr>) { drop(g); }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "p_named_drop" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_named_drop(G); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_named_scope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_named_scope(G); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_named_letscope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_named_letscope(G); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_named_assign" => { let mut s = G; let n = G; ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_named_assign(&mut s, n); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_named_replace" => { let mut s = G; let n = G; ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_named_replace(&mut s, n); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_named_takedisc" => { let mut s = Some(G); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_named_takedisc(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_named_takelocal" => { let mut s = Some(G); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_named_takelocal(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_named_setnone" => { let mut s = Some(G); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_named_setnone(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_named_clear" => { let mut v = vec![G]; ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_named_clear(&mut v); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(v); }
        "p_gen_drop" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_gen_drop(mk_impl()); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_gen_scope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_gen_scope(mk_impl()); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_gen_letscope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_gen_letscope(mk_impl()); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_gen_assign" => { let mut s = mk_impl(); let n = mk_impl(); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_gen_assign(&mut s, n); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_gen_replace" => { let mut s = mk_impl(); let n = mk_impl(); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_gen_replace(&mut s, n); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_gen_takedisc" => { let mut s = Some(mk_impl()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_gen_takedisc(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_gen_takelocal" => { let mut s = Some(mk_impl()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_gen_takelocal(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_gen_setnone" => { let mut s = Some(mk_impl()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_gen_setnone(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_gen_clear" => { let mut v = vec![mk_impl()]; ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_gen_clear(&mut v); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(v); }
        "p_dyn_drop" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_dyn_drop(mk_dyn()); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_dyn_scope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_dyn_scope(mk_dyn()); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_dyn_letscope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_dyn_letscope(mk_dyn()); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_dyn_assign" => { let mut s = mk_dyn(); let n = mk_dyn(); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_dyn_assign(&mut s, n); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_dyn_replace" => { let mut s = mk_dyn(); let n = mk_dyn(); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_dyn_replace(&mut s, n); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_dyn_takedisc" => { let mut s = Some(mk_dyn()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_dyn_takedisc(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_dyn_takelocal" => { let mut s = Some(mk_dyn()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_dyn_takelocal(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_dyn_setnone" => { let mut s = Some(mk_dyn()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_dyn_setnone(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_dyn_clear" => { let mut v = vec![mk_dyn()]; ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_dyn_clear(&mut v); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(v); }
        "p_impl_drop" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_impl_drop(mk_impl()); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_impl_scope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_impl_scope(mk_impl()); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_impl_letscope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_impl_letscope(mk_impl()); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_impl_takedisc" => { let mut s = Some(mk_impl()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_impl_takedisc(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_impl_takelocal" => { let mut s = Some(mk_impl()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_impl_takelocal(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_impl_setnone" => { let mut s = Some(mk_impl()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_impl_setnone(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_impl_clear" => { let mut v = vec![mk_impl()]; ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_impl_clear(&mut v); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(v); }
        "p_any_drop" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_any_drop(mk_any()); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_any_scope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_any_scope(mk_any()); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_any_letscope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_any_letscope(mk_any()); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_any_assign" => { let mut s = mk_any(); let n = mk_any(); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_any_assign(&mut s, n); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_any_replace" => { let mut s = mk_any(); let n = mk_any(); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_any_replace(&mut s, n); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_any_takedisc" => { let mut s = Some(mk_any()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_any_takedisc(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_any_takelocal" => { let mut s = Some(mk_any()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_any_takelocal(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_any_setnone" => { let mut s = Some(mk_any()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_any_setnone(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_any_clear" => { let mut v = vec![mk_any()]; ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_any_clear(&mut v); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(v); }
        "p_arc_drop" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_arc_drop(std::sync::Arc::<dyn Tr>::from(mk_dyn())); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_arc_scope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_arc_scope(std::sync::Arc::<dyn Tr>::from(mk_dyn())); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_arc_letscope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_arc_letscope(std::sync::Arc::<dyn Tr>::from(mk_dyn())); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_arc_assign" => { let mut s = std::sync::Arc::<dyn Tr>::from(mk_dyn()); let n = std::sync::Arc::<dyn Tr>::from(mk_dyn()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_arc_assign(&mut s, n); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_arc_replace" => { let mut s = std::sync::Arc::<dyn Tr>::from(mk_dyn()); let n = std::sync::Arc::<dyn Tr>::from(mk_dyn()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_arc_replace(&mut s, n); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_arc_takedisc" => { let mut s = Some(std::sync::Arc::<dyn Tr>::from(mk_dyn())); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_arc_takedisc(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_arc_takelocal" => { let mut s = Some(std::sync::Arc::<dyn Tr>::from(mk_dyn())); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_arc_takelocal(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_arc_setnone" => { let mut s = Some(std::sync::Arc::<dyn Tr>::from(mk_dyn())); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_arc_setnone(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_arc_clear" => { let mut v = vec![std::sync::Arc::<dyn Tr>::from(mk_dyn())]; ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_arc_clear(&mut v); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(v); }
        "p_field_drop" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_field_drop(Holder { g: mk_dyn() }); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_field_scope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_field_scope(Holder { g: mk_dyn() }); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_field_letscope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_field_letscope(Holder { g: mk_dyn() }); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_field_assign" => { let mut s = Holder { g: mk_dyn() }; let n = Holder { g: mk_dyn() }; ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_field_assign(&mut s, n); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_field_replace" => { let mut s = Holder { g: mk_dyn() }; let n = Holder { g: mk_dyn() }; ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_field_replace(&mut s, n); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_field_takedisc" => { let mut s = Some(Holder { g: mk_dyn() }); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_field_takedisc(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_field_takelocal" => { let mut s = Some(Holder { g: mk_dyn() }); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_field_takelocal(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_field_setnone" => { let mut s = Some(Holder { g: mk_dyn() }); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_field_setnone(&mut s); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(s); }
        "p_field_clear" => { let mut v = vec![Holder { g: mk_dyn() }]; ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_field_clear(&mut v); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(v); }
        "p_rpit_drop" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_rpit_drop(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_rpit_scope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_rpit_scope(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_rpit_temp" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_rpit_temp(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_rpit_under" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_rpit_under(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_rpit_fwd" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); let r = p_rpit_fwd(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(r); }
        "p_rdyn_drop" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_rdyn_drop(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_rdyn_scope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_rdyn_scope(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_rdyn_temp" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_rdyn_temp(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_rdyn_under" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_rdyn_under(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_rdyn_fwd" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); let r = p_rdyn_fwd(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(r); }
        "p_rnamed_drop" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_rnamed_drop(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_rnamed_scope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_rnamed_scope(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_rnamed_temp" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_rnamed_temp(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_rnamed_under" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_rnamed_under(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_rnamed_fwd" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); let r = p_rnamed_fwd(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst); drop(r); }
        "p_slot_stlocal" => { *SLOT.lock().unwrap() = Some(mk_dynsend()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_slot_stlocal(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_slot_stdrop" => { *SLOT.lock().unwrap() = Some(mk_dynsend()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_slot_stdrop(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_slot_stdisc" => { *SLOT.lock().unwrap() = Some(mk_dynsend()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_slot_stdisc(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "p_slot_stnone" => { *SLOT.lock().unwrap() = Some(mk_dynsend()); ARMED.store(true, std::sync::atomic::Ordering::SeqCst); p_slot_stnone(); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "c_u32_drop" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); c_u32_drop(1u32); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "c_string_drop" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); c_string_drop(String::new()); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "c_other_drop" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); c_other_drop(Box::new(QuietO)); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "c_other_scope" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); c_other_scope(Box::new(QuietO)); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        "c_quiet_dyn_drop" => {  ARMED.store(true, std::sync::atomic::Ordering::SeqCst); c_quiet_dyn_drop(Box::new(Quiet)); ARMED.store(false, std::sync::atomic::Ordering::SeqCst);  }
        _ => panic!("unknown probe"),
    }
}
