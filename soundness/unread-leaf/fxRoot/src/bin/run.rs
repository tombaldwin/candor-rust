fn main() {
    println!("u5_crate={}", rootlib::zz::u5_crate());
    println!("u5_super={}", rootlib::zz::u5_super());
    println!("u5_use={}", rootlib::zz::u5_use());
    println!("u3_superglob={}", rootlib::zz::u3_superglob());
    println!("u4_modglob={}", rootlib::kid::u4_modglob());
    println!("pure:c_local_only={} c_prelude={} c_kid_local={}", rootlib::zz::c_local_only(), rootlib::zz::c_prelude(vec![]), rootlib::kid::c_kid_local());
}
