fn main() {
    let s = slib::S;
    println!("s1_root_crate={}", slib::s1_root_crate());
    println!("s2_root_self={}", slib::s2_root_self());
    println!("s3_child_super={}", slib::k::s3_child_super());
    println!("s4_nested_call={}", slib::s4_nested_call());
    println!("s5_inner_block={}", slib::s5_inner_block());
    println!("s6_closure={}", slib::s6_closure());
    println!("s7_method={}", s.s7_method());
    println!("s8_modlevel_use={}", slib::k::s8_modlevel_use());
    println!("s9_classified={}", slib::k::s9_classified());
    println!("s10_macro_call={}", slib::s10_macro_call());
    println!("s11_macro_minted={}", slib::s11_macro_minted());
    println!("s12_transitive={}", slib::s12_transitive());
    println!("s13_outer_glob={}", slib::k::s13_outer_glob());
    println!("s14_mixed={}", slib::s14_mixed());
    println!("pure:c_plain={} c_block_item={} c_read_glob={} ck_local={} ck_use={} ck_outer_glob={} ck_block_use={}",
        slib::c_plain(), slib::c_block_item(), slib::c_read_glob(), slib::k::ck_local(), slib::k::ck_use(),
        slib::k::ck_outer_glob(), slib::k::ck_block_use());
}
