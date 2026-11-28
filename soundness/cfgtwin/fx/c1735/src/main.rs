use fxdep_c1735::de::*;
pub struct Loud; pub struct Calm;
impl Deserialize for Loud { fn deserialize(_d: u8) -> Self { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); Loud } }
impl Deserialize for Calm { fn deserialize(_d: u8) -> Self { let _ = std::hint::black_box(b"x").len(); Calm } }
pub fn r1735_e() { let _ = <Loud as Deserialize>::deserialize(1); }
pub fn r1735_q() { let _ = <Calm as Deserialize>::deserialize(1); }
pub fn r1735c_e() { let _ = <Loud as fxdep_c1735::de::Deserialize>::deserialize(1); }
pub fn r1735d_e() { let _ = Loud::deserialize(1); }
fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "r1735_e" => r1735_e(), "r1735_q" => r1735_q(),
        "r1735c_e" => r1735c_e(), "r1735d_e" => r1735d_e(),
        _ => panic!(),
    }
}
