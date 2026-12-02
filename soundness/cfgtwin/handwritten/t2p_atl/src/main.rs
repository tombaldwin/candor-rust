#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]
pub trait Shout { fn shout(&self); }
pub trait Mute { fn mute(&self) -> u8; }

pub struct B; pub struct QB;
pub fn t2p_at_fnbody_item_e(b: &B) { #[fxdep_t2p_pm::loudify_b(B)] struct Local; b.shout() }
pub fn t2p_at_fnbody_item_p(q: &QB) -> u8 { #[fxdep_t2p_pm::hushify_b(QB)] struct LocalQ; q.mute() }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_at_fnbody_item_e" => { let _ = t2p_at_fnbody_item_e(&B); }
        "t2p_at_fnbody_item_p" => { let _ = t2p_at_fnbody_item_p(&QB); }
        _ => panic!("unknown probe"),
    }
}
