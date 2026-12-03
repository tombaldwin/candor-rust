#![allow(unused, dead_code, non_camel_case_types)]
macro_rules! mark { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() }; }
trait Tr2191 { fn go_2191(&self); }
struct Quiet2191; impl Tr2191 for Quiet2191 { fn go_2191(&self) {} }
fn mk2191_dup() -> Vec<impl Tr2191> { struct L; impl Tr2191 for L { fn go_2191(&self) { mark!(); } } vec![L] }
pub fn r2191_proj_dup_e<I: IntoIterator>(i: I) where I::Item: Tr2191 { for x in i { x.go_2191(); } }
trait Tr2191c { fn go_2191c(&self); }
struct Quiet2191c; impl Tr2191c for Quiet2191c { fn go_2191c(&self) {} }
struct Loud2191c; impl Tr2191c for Loud2191c { fn go_2191c(&self) { mark!(); } }
pub fn r2191_proj_ctl_e<I: IntoIterator>(i: I) where I::Item: Tr2191c { for x in i { x.go_2191c(); } }
trait Tr2191q { fn go_2191q(&self); }
struct Quiet2191q; impl Tr2191q for Quiet2191q { fn go_2191q(&self) {} }
fn mk2191_q() -> Vec<impl Tr2191q> { struct L; impl Tr2191q for L { fn go_2191q(&self) { let _ = std::hint::black_box(5u8); } } vec![L] }
pub fn r2191_proj_q<I: IntoIterator>(i: I) where I::Item: Tr2191q { for x in i { x.go_2191q(); } }
fn main() {
    let a = std::env::args().nth(1).unwrap();
    match a.as_str() {
        "r2191_proj_dup_e" => { r2191_proj_dup_e(mk2191_dup()); }
        "r2191_proj_ctl_e" => { r2191_proj_ctl_e(vec![Loud2191c]); }
        "r2191_proj_q" => { r2191_proj_q(mk2191_q()); }
        _ => panic!(),
    }
}
