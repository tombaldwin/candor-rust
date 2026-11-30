fn main() {
    println!("u10_cfgif_glob={}", klib::u10_cfgif_glob());
    println!("via_fwd3={}", klib::via_fwd3(&klib::zz::Z));
    println!("pure:via_fwd3_vis={}", klib::via_fwd3(&klib::vis::V));
}
