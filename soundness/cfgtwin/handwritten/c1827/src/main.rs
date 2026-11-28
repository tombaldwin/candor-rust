macro_rules! mrf { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); }; }
macro_rules! r#mrg { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); }; }
macro_rules! mrfq { () => { let _ = std::hint::black_box(b"x").len(); }; }
macro_rules! r#mrgq { () => { let _ = std::hint::black_box(b"x").len(); }; }
pub fn r1827_e() { r#mrf!(); }
pub fn r1827_q() { r#mrfq!(); }
pub fn r1827b_e() { mrg!(); }
pub fn r1827b_q() { mrgq!(); }
pub fn r1827c_e() { mrf!(); }
// Fable merge review block 1: a name raw BECAUSE it is a keyword must stay raw (item level, nested in a template, `r#try`)
macro_rules! r#yield { ($v:expr) => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } }
pub fn r1827kw_top_e() { r#yield!(1); }
macro_rules! r#async { () => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } }
pub fn r1827kw_async_e() { r#async!(); }
macro_rules! r#try { ($e:expr) => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap() } }
pub fn r1827kw_try_e() { r#try!(1); }
macro_rules! outer_kw { ($($b:tt)*) => {{ macro_rules! r#yield { ($v:expr) => { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } } $($b)* }}; }
pub fn r1827kw_nested_e() { outer_kw! { r#yield!(1); } }
fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "r1827_e" => r1827_e(), "r1827_q" => r1827_q(),
        "r1827b_e" => r1827b_e(), "r1827kw_top_e" => r1827kw_top_e(), "r1827kw_async_e" => r1827kw_async_e(), "r1827kw_try_e" => r1827kw_try_e(), "r1827kw_nested_e" => r1827kw_nested_e(), "r1827c_e" => r1827c_e(), "r1827b_q" => r1827b_q(),
        _ => panic!(),
    }
}
