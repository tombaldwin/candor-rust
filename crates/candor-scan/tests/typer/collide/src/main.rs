// Lane rust-typer-t2a: candor keys these impls alike (generic arguments dropped, a macro self type), so the typer's
// precise edge must not join the key (shapes of rust-ra-shadow R1848 and R1829). `_e` writes, `_q` is pure.
fn wr() { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); }
pub trait Tr { fn m(&self); }
impl Tr for Box<i8> { fn m(&self) { wr() } }
impl Tr for Box<u8> { fn m(&self) {} }
pub fn collide_box_e() { <Box<i8> as Tr>::m(&Box::new(1i8)) }
pub fn collide_box_q() { <Box<u8> as Tr>::m(&Box::new(1u8)) }
pub struct W<T>(pub T);
macro_rules! nz { ($t:ty) => { $crate::W<$t> } }
pub trait Rec { fn record(&self); }
impl Rec for nz!(u8) { fn record(&self) { wr() } }
impl Rec for nz!(u16) { fn record(&self) {} }
pub fn collide_mac_e() { W(1u8).record() }
pub fn collide_mac_q() { W(1u16).record() }
fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "collide_box_e" => collide_box_e(), "collide_box_q" => collide_box_q(),
        "collide_mac_e" => collide_mac_e(), "collide_mac_q" => collide_mac_q(),
        _ => panic!(),
    }
}
