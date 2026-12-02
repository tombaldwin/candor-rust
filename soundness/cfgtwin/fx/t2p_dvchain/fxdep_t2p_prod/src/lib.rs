#![allow(unused, dead_code)]
pub trait Go { fn go(&self); }
pub trait Gq { fn gq(&self); }
pub trait Sneak { fn sneak(&self); }
pub trait Calm { fn calm(&self) -> u8; }
pub trait LoadIt { fn load_it(&self); }
pub trait LoadItH { fn load_it_h(&self); }
pub struct PL; impl Go for PL { fn go(&self) {} }
pub struct PS; impl Sneak for PS { fn sneak(&self) {} }
#[derive(fxdep_t2p_pm::Go)] pub struct A;     #[derive(fxdep_t2p_pm::Gq)] pub struct QA;
#[derive(fxdep_t2p_pm::LoudDrop)] pub struct D;  #[derive(fxdep_t2p_pm::QuietDrop)] pub struct QD;
#[derive(fxdep_t2p_pm::Other)] pub struct C;     #[derive(fxdep_t2p_pm::Other2)] pub struct QC;
pub fn lib_gen_s<T: Sneak>(t: &T) { t.sneak() }
pub fn lib_gen_c<T: Calm>(t: &T) -> u8 { t.calm() }
// R1803 proc-macro half: EVERY implementor of LoadIt is made by a proc macro
pub struct T; fxdep_t2p_pm::make_impl!(T);
pub struct TQ; fxdep_t2p_pm::make_qimpl!(TQ);
// the control: ONE hand-written pure implementor beside the macro-made one
pub struct TH; fxdep_t2p_pm::make_impl_h!(TH);
pub struct HP; impl LoadItH for HP { fn load_it_h(&self) {} }
fxdep_t2p_pm::make_boom!(pc_boom);
fxdep_t2p_pm::make_qboom!(pc_qboom);
pub fn pc_hand() { ::std::fs::write(::std::env::var("MARK").unwrap(), b"x").unwrap(); }
