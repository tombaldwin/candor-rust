macro_rules! mrf { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); }; }
macro_rules! r#mrg { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); }; }
macro_rules! mrfq { () => { let _ = std::hint::black_box(b"x").len(); }; }
macro_rules! r#mrgq { () => { let _ = std::hint::black_box(b"x").len(); }; }
pub fn r1827_e() { r#mrf!(); }
pub fn r1827_q() { r#mrfq!(); }
pub fn r1827b_e() { mrg!(); }
pub fn r1827b_q() { mrgq!(); }
pub fn r1827c_e() { mrf!(); }
fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "r1827_e" => r1827_e(), "r1827_q" => r1827_q(),
        "r1827b_e" => r1827b_e(), "r1827c_e" => r1827c_e(), "r1827b_q" => r1827b_q(),
        _ => panic!(),
    }
}
