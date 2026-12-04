#![allow(unused, dead_code)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
trait TrH { fn tag_h(&self) -> u8 { 0 } }
struct QuietH; impl TrH for QuietH {}
struct LoudX; impl Drop for LoudX { fn drop(&mut self) { mark!(); } }
pub fn p_dropu32_q(x: u32) { drop(x); }
pub fn p_dropdynother_q(g: Box<dyn TrH>) { drop(g); }
pub fn p_dropstring_q(s: String) { drop(s); }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "p_dropu32_q" => p_dropu32_q(1),
        "p_dropdynother_q" => p_dropdynother_q(Box::new(QuietH)),
        "p_dropstring_q" => p_dropstring_q(String::new()),
        _ => panic!("unknown probe"),
    }
}
