fn main() {
    println!("u1_modglob={}", ulib::u1_modglob());
    println!("u2_sibling_glob={}", ulib::m::u2_sibling_glob());
    println!("u9_transitive={}", ulib::t9::u9_transitive());
    println!("u6a_bodyglob_crate={}", ulib::b6::u6a_bodyglob_crate());
    println!("u6a_bodyglob_super={}", ulib::b6::u6a_bodyglob_super());
    println!("u12_assoc={}", ulib::t12::u12_assoc());
    println!("u13_minted={}", ulib::t13::u13_minted());
    println!("c3_glob_std_path={}", ulib::m::c3_glob_std_path());
    println!("c7_classified={}", ulib::m::c7_classified());
    println!("c7_root_classified={}", ulib::c7_root_classified());
    println!("pure:c1_root_local={} c1_glob_shadowed={} c2={} c4_read_glob={} c8_closure={} c_b6_local={} o_local={} o_prelude={}",
        ulib::c1_root_local(), ulib::m::c1_glob_shadowed(), ulib::m::c2_glob_prelude(vec![1]), ulib::m::c4_read_glob(),
        ulib::m::c8_closure(), ulib::b6::c_b6_local(), ulib::o::o_local(), ulib::o::o_prelude(vec![]));
}
