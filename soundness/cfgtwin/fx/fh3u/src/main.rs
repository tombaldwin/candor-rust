#![allow(unused)]
fn eff() { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); }
pub trait SchemeExt { fn default_port(&self) -> Option<u16>; fn quiet_port(&self) -> Option<u16>; }
impl SchemeExt for fxdep_fh3u::Scheme { fn default_port(&self) -> Option<u16> { eff(); None } fn quiet_port(&self) -> Option<u16> { None } }
pub fn fh3u_e() { let u = fxdep_fh3u::Uri; let s = u.scheme().unwrap_or(&fxdep_fh3u::Scheme::HTTP); let _ = s.default_port(); }
pub fn fh3u_q() { let u = fxdep_fh3u::Uri; let s = u.scheme().unwrap_or(&fxdep_fh3u::Scheme::HTTP); let _ = s.quiet_port(); }
fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "fh3u_e" => { fh3u_e(); }
        "fh3u_q" => { fh3u_q(); }
        _ => panic!("unknown probe"),
    }
}
