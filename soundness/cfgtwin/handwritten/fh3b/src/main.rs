#![allow(unused)]
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::task::{Context, Poll};
fn eff() { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); }
fn block<F: Future>(f: F) -> F::Output { let mut f = Box::pin(f); let w = std::task::Waker::noop(); let mut c = Context::from_waker(w); loop { if let Poll::Ready(v) = f.as_mut().poll(&mut c) { return v; } } }

// (B) sqlx-core `BufferedSocket::flush`: `.await` on a PROVIDED trait method of a generic-parameter field, returning a local future
pub trait Sock { fn flush(&mut self) -> Fl<'_, Self> where Self: Sized { Fl { s: self } } fn calm(&mut self) -> Cm<'_, Self> where Self: Sized { Cm { s: self } } }
pub struct Fl<'a, S: ?Sized> { s: &'a mut S }
impl<S: Sock + ?Sized> Future for Fl<'_, S> { type Output = (); fn poll(self: Pin<&mut Self>, _c: &mut Context<'_>) -> Poll<()> { eff(); Poll::Ready(()) } }
pub struct Cm<'a, S: ?Sized> { s: &'a mut S }
impl<S: Sock + ?Sized> Future for Cm<'_, S> { type Output = (); fn poll(self: Pin<&mut Self>, _c: &mut Context<'_>) -> Poll<()> { Poll::Ready(()) } }
pub struct Tcp; impl Sock for Tcp {}
pub struct Buffered<S> { socket: S }
impl<S: Sock> Buffered<S> {
    pub async fn b_flush(&mut self) { self.socket.flush().await }
    pub async fn b_calm(&mut self) { self.socket.calm().await }
}
pub fn fh3b_await_e() { block(Buffered { socket: Tcp }.b_flush()) }
pub fn fh3b_await_q() { block(Buffered { socket: Tcp }.b_calm()) }

// R2061 (sqlx-core `Floating::into_idle`): a field typed by the struct's generic parameter, the impl instantiates it
pub struct Live; impl Live { pub fn into_idle(self) { eff() } }
pub struct Calm; impl Calm { pub fn settle(self) {} }
pub struct Floating<C> { inner: C }
impl Floating<Live> { pub fn f_into_idle(self) { self.inner.into_idle() } }
impl Floating<Calm> { pub fn f_settle(self) { self.inner.settle() } }
pub fn fh3b_gparam_e() { Floating { inner: Live }.f_into_idle() }
pub fn fh3b_gparam_q() { Floating { inner: Calm }.f_settle() }

// (B) cc `StderrForwarder::forward_available`: a std handle bound out of an Option<(T, U)> field payload
pub struct Fw { inner: Option<(std::process::Command, Vec<u8>)> }
impl Fw { pub fn fh3b_pat_e(&mut self) { if let Some((cmd, _buf)) = self.inner.as_mut() { let _ = cmd.status(); } } }
pub struct Fq { inner: Option<(String, Vec<u8>)> }
impl Fq { pub fn fh3b_pat_q(&mut self) -> usize { if let Some((s, _buf)) = self.inner.as_mut() { s.len() } else { 0 } } }
// (the probes are the METHODS: the dispatcher builds the `Command`, whose construction is itself classified `Exec`)

// (B) criterion `base_dir_exists`: `&Path::to_owned()` / `join` then a std Fs member on the owned PathBuf. The probe is the Fs READ;
// the dispatcher writes the marker on its answer, so the marker records that the read ran.
fn base_dir_e(out: &Path) -> bool { let mut d = out.to_owned(); d.push("."); d.exists() }
fn base_dir_q(out: &Path) -> bool { let mut d = out.to_owned(); d.push("."); d.is_absolute() }
fn joined_e(out: &Path) -> bool { let d = out.join("."); d.exists() }
pub fn fh3b_owned_e() -> bool { base_dir_e(Path::new("/")) }
pub fn fh3b_owned_q() -> bool { base_dir_q(Path::new("/")) }
pub fn fh3b_join_e() -> bool { joined_e(Path::new("/")) }

// (B) ureq-proto `Call::read`: a crate method called on `x.as_mut().unwrap()` of an Option<Local> field
pub enum BodyReader { A } impl BodyReader { pub fn read(&mut self, _i: &[u8]) -> usize { eff(); 0 } pub fn peek(&mut self) -> usize { 0 } }
pub struct St { reader: Option<BodyReader> }
pub struct CallR { st: St }
impl CallR { pub fn c_read(&mut self) -> usize { let rbm = self.st.reader.as_mut().unwrap(); rbm.read(&[]) } pub fn c_peek(&mut self) -> usize { let rbm = self.st.reader.as_mut().unwrap(); rbm.peek() } }
pub fn fh3b_opt_e() { CallR { st: St { reader: Some(BodyReader::A) } }.c_read(); }
pub fn fh3b_opt_q() { CallR { st: St { reader: Some(BodyReader::A) } }.c_peek(); }

// (B) async-lock `LockInner::poll_with_strategy`: a crate method on `self.f.as_mut().unwrap()` the chain typer carried as `Option`
pub struct Acq; impl Acq { pub fn poll_strat(self: Pin<&mut Self>) { eff() } pub fn hold_strat(self: Pin<&mut Self>) {} }
fn optmis_e(a: Pin<&mut Option<Acq>>) { a.as_pin_mut().unwrap().poll_strat() }
fn optmis_q(a: Pin<&mut Option<Acq>>) { a.as_pin_mut().unwrap().hold_strat() }
pub fn fh3b_optmis_e() { let mut o = Some(Acq); optmis_e(Pin::new(&mut o)) }
pub fn fh3b_optmis_q() { let mut o = Some(Acq); optmis_q(Pin::new(&mut o)) }
fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "fh3b_owned_e" => { if fh3b_owned_e() { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } }
        "fh3b_join_e" => { if fh3b_join_e() { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } }
        "fh3b_owned_q" => { fh3b_owned_q(); }
        "fh3b_pat_e" => { let mut c = std::process::Command::new("sh"); c.arg("-c").arg("echo x > \"$MARK\""); Fw { inner: Some((c, vec![])) }.fh3b_pat_e() }
        "fh3b_pat_q" => { Fq { inner: Some((String::new(), vec![])) }.fh3b_pat_q(); }
        "fh3b_await_e" => { fh3b_await_e(); }
        "fh3b_await_q" => { fh3b_await_q(); }
        "fh3b_gparam_e" => { fh3b_gparam_e(); }
        "fh3b_gparam_q" => { fh3b_gparam_q(); }
        "fh3b_opt_e" => { fh3b_opt_e(); }
        "fh3b_opt_q" => { fh3b_opt_q(); }
        "fh3b_optmis_e" => { fh3b_optmis_e(); }
        "fh3b_optmis_q" => { fh3b_optmis_q(); }
        _ => panic!("unknown probe"),
    }
}
