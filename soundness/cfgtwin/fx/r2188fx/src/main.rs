#![allow(unused, dead_code, non_camel_case_types)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
use std::sync::{OnceLock, mpsc};
trait Tr2188a: Sync + Send { fn go_2188a(&self); }
struct Quiet2188a; impl Tr2188a for Quiet2188a { fn go_2188a(&self) {} }
static REG2188A: OnceLock<Box<dyn Tr2188a>> = OnceLock::new();
fn init2188a() { struct L; impl Tr2188a for L { fn go_2188a(&self) { mark!(); } } let _ = REG2188A.set(Box::new(L)); }
pub fn r2188_static_dup_e() { REG2188A.get().unwrap().go_2188a(); }
trait Tr2188b: Sync + Send { fn go_2188b(&self); }
struct Quiet2188b; impl Tr2188b for Quiet2188b { fn go_2188b(&self) {} }
struct Loud2188b; impl Tr2188b for Loud2188b { fn go_2188b(&self) { mark!(); } }
static REG2188B: OnceLock<Box<dyn Tr2188b>> = OnceLock::new();
fn init2188b() { let _ = REG2188B.set(Box::new(Loud2188b)); }
pub fn r2188_static_ctl_e() { REG2188B.get().unwrap().go_2188b(); }
trait Tr2188c: Sync + Send { fn go_2188c(&self); }
struct Quiet2188c; impl Tr2188c for Quiet2188c { fn go_2188c(&self) {} }
static REG2188C: OnceLock<Box<dyn Tr2188c>> = OnceLock::new();
fn init2188c() { struct L; impl Tr2188c for L { fn go_2188c(&self) { mark!(); } } let _ = REG2188C.set(Box::new(L)); }
pub fn r2188_static_typed_e() { let j: &dyn Tr2188c = &**REG2188C.get().unwrap(); j.go_2188c(); }
trait Tr2188d: Send { fn go_2188d(&self); }
struct Quiet2188d; impl Tr2188d for Quiet2188d { fn go_2188d(&self) {} }
fn send2188d(tx: mpsc::Sender<Box<dyn Tr2188d>>) { struct L; impl Tr2188d for L { fn go_2188d(&self) { mark!(); } } tx.send(Box::new(L)).unwrap(); }
pub fn r2188_chan_dup_e(rx: mpsc::Receiver<Box<dyn Tr2188d>>) { rx.recv().unwrap().go_2188d(); }
trait Tr2188e: Send { fn go_2188e(&self); }
struct Quiet2188e; impl Tr2188e for Quiet2188e { fn go_2188e(&self) {} }
struct Loud2188e; impl Tr2188e for Loud2188e { fn go_2188e(&self) { mark!(); } }
fn send2188e(tx: mpsc::Sender<Box<dyn Tr2188e>>) { tx.send(Box::new(Loud2188e)).unwrap(); }
pub fn r2188_chan_ctl_e(rx: mpsc::Receiver<Box<dyn Tr2188e>>) { rx.recv().unwrap().go_2188e(); }
trait Tr2188f: Send { fn go_2188f(&self); }
struct Quiet2188f; impl Tr2188f for Quiet2188f { fn go_2188f(&self) {} }
fn send2188f(tx: mpsc::Sender<Box<dyn Tr2188f>>) { struct L; impl Tr2188f for L { fn go_2188f(&self) { mark!(); } } tx.send(Box::new(L)).unwrap(); }
pub fn r2188_chan_typed_e(rx: mpsc::Receiver<Box<dyn Tr2188f>>) { let j: Box<dyn Tr2188f> = rx.recv().unwrap(); j.go_2188f(); }
trait Tr2188q: Sync + Send { fn go_2188q(&self); }
struct Quiet2188q; impl Tr2188q for Quiet2188q { fn go_2188q(&self) { let _ = std::hint::black_box(3u8); } }
static REG2188Q: OnceLock<Box<dyn Tr2188q>> = OnceLock::new();
pub fn r2188_static_q() { let _ = REG2188Q.set(Box::new(Quiet2188q)); REG2188Q.get().unwrap().go_2188q(); }
trait Tr2188r: Send { fn go_2188r(&self); }
struct Quiet2188r; impl Tr2188r for Quiet2188r { fn go_2188r(&self) { let _ = std::hint::black_box(4u8); } }
pub fn r2188_chan_q(rx: mpsc::Receiver<Box<dyn Tr2188r>>) { rx.recv().unwrap().go_2188r(); }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "r2188_static_dup_e" => { init2188a(); r2188_static_dup_e(); }
        "r2188_static_ctl_e" => { init2188b(); r2188_static_ctl_e(); }
        "r2188_static_typed_e" => { init2188c(); r2188_static_typed_e(); }
        "r2188_chan_dup_e" => { let (tx, rx) = mpsc::channel(); send2188d(tx); r2188_chan_dup_e(rx); }
        "r2188_chan_ctl_e" => { let (tx, rx) = mpsc::channel(); send2188e(tx); r2188_chan_ctl_e(rx); }
        "r2188_chan_typed_e" => { let (tx, rx) = mpsc::channel(); send2188f(tx); r2188_chan_typed_e(rx); }
        "r2188_static_q" => { r2188_static_q(); }
        "r2188_chan_q" => { let (tx, rx) = mpsc::channel::<Box<dyn Tr2188r>>(); tx.send(Box::new(Quiet2188r)).unwrap(); r2188_chan_q(rx); }
        _ => panic!(),
    }
}
